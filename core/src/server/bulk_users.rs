// OpenSvn original code. Many accounts at once, from text pasted out of a spreadsheet or read
// from a CSV file: a preview that never carries a password back, then one write each of passwd,
// authz (groups) and the notes, all backed up and put back together when one of them fails.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::authz::{self, Parsed, SaveOptions, CONF_LOCK, DEFAULT_AUTHZ};
use super::env::Env;
use super::node::NodeResult;
use super::{access, notes, users};
use crate::svn::error::{CommandError, ErrorKind};

pub const MAX_ROWS: usize = 2000;
pub const MAX_BYTES: usize = 512 * 1024;
const NOTES_BACKUP_PREFIX: &str = "opensvn-notes.json.bak-";

// ------------------------------------------------------------------ the text

/// One line of the file (more than one when a quoted cell holds line breaks).
struct Record {
    line: usize,
    cells: Vec<String>,
    error: Option<String>,
}

/// A tab (pasted from Excel) or a comma: whichever comes first outside quotes.
fn delimiter_of(text: &str) -> char {
    let mut quoted = false;
    let mut comma = false;
    for c in text.chars() {
        match c {
            '"' => quoted = !quoted,
            '\t' if !quoted => return '\t',
            ',' if !quoted => comma = true,
            '\n' if !quoted && comma => return ',',
            _ => {}
        }
    }
    ','
}

/// CSV quoting rules: a cell that starts with `"` ends at the next single `"`, `""` is a quote.
fn records(text: &str) -> Vec<Record> {
    let delimiter = delimiter_of(text);
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    let mut line = 1;
    while chars.peek().is_some() {
        let mut record = Record { line, cells: Vec::new(), error: None };
        let mut cell = String::new();
        let (mut quoted, mut closed) = (false, false);
        while let Some(c) = chars.next() {
            if quoted {
                if c != '"' {
                    line += usize::from(c == '\n');
                    cell.push(c);
                } else if chars.next_if_eq(&'"').is_some() {
                    cell.push('"');
                } else {
                    (quoted, closed) = (false, true);
                }
            } else if c == delimiter {
                record.cells.push(std::mem::take(&mut cell));
                closed = false;
            } else if c == '\n' || (c == '\r' && chars.peek() == Some(&'\n')) {
                if c == '\r' {
                    chars.next();
                }
                line += 1;
                break;
            } else if c == '"' && cell.is_empty() && !closed {
                quoted = true;
            } else {
                if closed {
                    record.error = Some(tr!("引号后面还有别的内容"));
                }
                cell.push(c);
            }
        }
        if quoted {
            record.error = Some(tr!("引号没有配对"));
        }
        record.cells.push(cell);
        if record.error.is_some() || record.cells.iter().any(|c| !c.trim().is_empty()) {
            out.push(record);
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Column {
    Name,
    Password,
    Groups,
    Note,
}

// i18n-ignore-start: column titles accepted in the imported file
fn column_of(title: &str) -> Option<Column> {
    Some(match title.trim().to_lowercase().as_str() {
        "用户名" | "用户" | "账号" | "帐号" | "账户" | "登录名" | "登录账号" | "username" | "user" | "name" | "account"
        | "login" => Column::Name,
        "密码" | "口令" | "初始密码" | "登录密码" | "password" | "passwd" | "pwd" => Column::Password,
        "组" | "用户组" | "分组" | "所属组" | "group" | "groups" => Column::Groups,
        "备注" | "说明" | "note" | "notes" | "remark" | "comment" | "description" => Column::Note,
        _ => return None,
    })
}
// i18n-ignore-end

/// A first line that names a user-name column. `user` or `name` could also be an account, so an
/// English title needs a second known title beside it (or nothing else on the line).
fn header_of(cells: &[String]) -> Option<Vec<Option<Column>>> {
    let columns: Vec<Option<Column>> = cells.iter().map(|c| column_of(c)).collect();
    let titled = cells
        .iter()
        .zip(&columns)
        .any(|(c, col)| *col == Some(Column::Name) && (!c.trim().is_ascii() || c.trim().eq_ignore_ascii_case("username")));
    let has_name = columns.contains(&Some(Column::Name));
    let known = columns.iter().filter(|c| c.is_some()).count();
    let all = cells.iter().zip(&columns).all(|(c, col)| c.trim().is_empty() || col.is_some());
    (has_name && (titled || known >= 2 || all)).then_some(columns)
}

struct Row {
    line: usize,
    name: String,
    /// None: one will be generated.
    password: Option<String>,
    groups: Vec<String>,
    note: String,
    /// Why the line cannot be used. Never quotes a cell: a shifted column may hold a password.
    error: Option<String>,
    password_error: Option<String>,
}

struct File {
    rows: Vec<Row>,
    has_header: bool,
    ignored_columns: Vec<String>,
}

fn too_big(message: String) -> CommandError {
    CommandError::with_kind(ErrorKind::InvalidValue, message)
}

fn parse_file(text: &str) -> NodeResult<File> {
    if text.len() > MAX_BYTES {
        return Err(too_big(tr!("内容太大：最多 {value} KB，请分几次导入", value = MAX_BYTES / 1024)));
    }
    let mut records = records(text.trim_start_matches('\u{feff}'));
    let header = records.first().filter(|r| r.error.is_none()).and_then(|r| header_of(&r.cells));
    let has_header = header.is_some();
    let mut ignored_columns = Vec::new();
    if let Some(columns) = &header {
        let titles = records.remove(0).cells;
        ignored_columns = titles
            .iter()
            .zip(columns)
            .filter(|(t, c)| c.is_none() && !t.trim().is_empty())
            .map(|(t, _)| t.trim().to_string())
            .collect();
    }
    if records.len() > MAX_ROWS {
        return Err(too_big(tr!("行数太多：一次最多 {MAX_ROWS} 个用户，这里有 {n} 行", MAX_ROWS, n = records.len())));
    }
    let columns = header.unwrap_or_else(|| [Column::Name, Column::Password, Column::Groups, Column::Note].map(Some).to_vec());
    Ok(File { rows: records.into_iter().map(|r| row_of(r, &columns)).collect(), has_header, ignored_columns })
}

fn row_of(record: Record, columns: &[Option<Column>]) -> Row {
    let cell = |want: Column| {
        columns.iter().position(|c| *c == Some(want)).and_then(|i| record.cells.get(i)).map(String::as_str).unwrap_or("")
    };
    let name = cell(Column::Name).trim().to_string();
    // Not trimmed: spaces at either end are part of what was asked for, and passwd cannot keep them.
    let password = Some(cell(Column::Password)).filter(|p| !p.trim().is_empty()).map(str::to_string);
    let mut groups: Vec<String> = Vec::new();
    // i18n-ignore: separators accepted in the imported file
    for g in cell(Column::Groups).split(|c: char| c == ';' || c == '；' || c.is_whitespace()).filter(|g| !g.is_empty()) {
        if !groups.iter().any(|x| x == g) {
            groups.push(g.to_string());
        }
    }
    let note = notes::clean(cell(Column::Note));
    let error = if let Some(e) = record.error {
        Some(e)
    } else if record.cells.iter().skip(columns.len()).any(|c| !c.trim().is_empty()) {
        Some(tr!("列数太多（密码里有分隔符时要用英文双引号括起来）"))
    } else if name.is_empty() {
        Some(tr!("没有用户名"))
    } else if !users::valid_user_name(&name) {
        Some(tr!("用户名只能用字母、数字和 . _ @ -，并以字母或数字开头"))
    } else if let Some(i) = groups.iter().position(|g| !users::valid_group_name(g)) {
        Some(tr!("第 {value} 个组名无效：只能用字母、数字和 . _ -，并以字母或数字开头", value = i + 1))
    } else if note.chars().count() > notes::NOTE_MAX_CHARS {
        Some(tr!("备注最多 {value} 个字", value = notes::NOTE_MAX_CHARS))
    } else {
        None
    };
    let password_error = password.as_deref().and_then(|p| users::check_password(p).err()).map(|e| e.message);
    Row { line: record.line, name, password, groups, note, error, password_error }
}

// ------------------------------------------------------------------ what each line would do

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    New,
    Existing,
    Invalid,
    Duplicate,
}

#[derive(Debug, Clone, Serialize)]
pub struct PreviewRow {
    pub line: usize,
    /// For an existing account, the spelling passwd has. Empty when the cell is not safe to show.
    pub name: String,
    pub status: Status,
    pub reason: Option<String>,
    /// `given` or `generate`; only for new accounts.
    pub password: Option<&'static str>,
    pub groups: Vec<String>,
    /// Existing account: the groups it is not yet in.
    pub add_groups: Vec<String>,
    pub note: String,
    /// Existing account without a note: this one would be added.
    pub add_note: bool,
    pub disabled: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Counts {
    pub new: usize,
    pub existing: usize,
    pub invalid: usize,
    pub duplicate: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ImportPreview {
    pub rows: Vec<PreviewRow>,
    pub counts: Counts,
    pub has_header: bool,
    /// Titles of columns that are not read.
    pub ignored_columns: Vec<String>,
    /// Groups the new accounts need that are not defined yet.
    pub new_groups: Vec<String>,
    /// Further groups that would be created only when existing accounts get their groups added.
    pub new_groups_for_existing: Vec<String>,
    pub passwd_sha256: String,
    pub authz_sha256: String,
    /// authz cannot be understood: groups cannot be written until it is repaired.
    pub authz_errors: Vec<authz::ParseError>,
    pub sasl_repos: Vec<String>,
    pub max_rows: usize,
    pub max_bytes: usize,
}

struct State {
    passwd: String,
    authz: String,
    authz_exists: bool,
    parsed: Parsed,
    notes: notes::NotesFile,
    notes_damaged: bool,
}

fn state_of(env: &Env) -> NodeResult<State> {
    let passwd = users::read_passwd(env)?;
    let (authz, authz_exists) = authz::read_current(env)?;
    let parsed = authz::parse(if authz_exists { &authz } else { DEFAULT_AUTHZ });
    let (notes, notes_damaged) = notes::read_json::<notes::NotesFile>(env, &notes::path_of(env))?;
    Ok(State { passwd, authz, authz_exists, parsed, notes, notes_damaged })
}

fn judge(file: &File, state: &State) -> Vec<PreviewRow> {
    // Lower-case name -> (stored spelling, disabled); an active line wins over a disabled one.
    let mut accounts: HashMap<String, (String, bool)> = HashMap::new();
    for (name, disabled) in users::passwd_entries(&state.passwd) {
        let entry = accounts.entry(name.to_ascii_lowercase()).or_insert_with(|| (name.clone(), disabled));
        entry.1 &= disabled;
    }
    let groups: HashMap<&str, HashSet<&str>> =
        state.parsed.groups.iter().map(|g| (g.name.as_str(), g.members.iter().map(String::as_str).collect())).collect();
    let mut seen: HashSet<String> = HashSet::new();
    file.rows
        .iter()
        .map(|row| {
            let mut out = PreviewRow {
                line: row.line,
                name: String::new(),
                status: Status::Invalid,
                reason: None,
                password: None,
                groups: vec![],
                add_groups: vec![],
                note: String::new(),
                add_note: false,
                disabled: false,
            };
            let key = row.name.to_ascii_lowercase();
            let existing = accounts.get(&key);
            // The password of an existing account is never read, so a bad one does not matter.
            let error = row.error.clone().or_else(|| row.password_error.clone().filter(|_| existing.is_none()));
            if let Some(reason) = error {
                // Something like `name;password` in the name cell must not come back.
                let unsafe_name =
                    // i18n-ignore: separators that are not allowed in names
                    row.name.len() > 64 || row.name.contains(|c: char| c.is_whitespace() || ";:=,|，；".contains(c));
                out.name = if unsafe_name { String::new() } else { row.name.clone() };
                out.reason = Some(reason);
                return out;
            }
            out.name = existing.map_or_else(|| row.name.clone(), |(n, _)| n.clone());
            out.groups = row.groups.clone();
            out.note = row.note.clone();
            if !seen.insert(key) {
                out.status = Status::Duplicate;
                out.reason = Some(tr!("文件里前面已经有这个用户名，这一行不导入"));
                return out;
            }
            match existing {
                Some((stored, disabled)) => {
                    out.status = Status::Existing;
                    out.disabled = *disabled;
                    out.add_groups = row
                        .groups
                        .iter()
                        .filter(|g| !groups.get(g.as_str()).is_some_and(|m| m.contains(stored.as_str())))
                        .cloned()
                        .collect();
                    out.add_note = !row.note.is_empty() && !state.notes.users.contains_key(stored);
                }
                None => {
                    out.status = Status::New;
                    out.password = Some(if row.password.is_some() { "given" } else { "generate" });
                }
            }
            out
        })
        .collect()
}

fn missing_groups<'a>(parsed: &Parsed, wanted: impl Iterator<Item = &'a String>) -> Vec<String> {
    let mut seen: HashSet<&str> = parsed.groups.iter().map(|g| g.name.as_str()).collect();
    wanted.filter(|g| seen.insert(g.as_str())).cloned().collect()
}

pub fn preview(env: &Env, text: &str) -> NodeResult<ImportPreview> {
    let file = parse_file(text)?;
    let state = state_of(env)?;
    let rows = judge(&file, &state);
    let mut counts = Counts::default();
    for r in &rows {
        match r.status {
            Status::New => counts.new += 1,
            Status::Existing => counts.existing += 1,
            Status::Invalid => counts.invalid += 1,
            Status::Duplicate => counts.duplicate += 1,
        }
    }
    let new_groups = missing_groups(&state.parsed, rows.iter().filter(|r| r.status == Status::New).flat_map(|r| &r.groups));
    let mut new_groups_for_existing = missing_groups(&state.parsed, rows.iter().flat_map(|r| &r.add_groups));
    new_groups_for_existing.retain(|g| !new_groups.contains(g));
    Ok(ImportPreview {
        counts,
        has_header: file.has_header,
        ignored_columns: file.ignored_columns,
        new_groups,
        new_groups_for_existing,
        passwd_sha256: authz::sha_of(&state.passwd),
        authz_sha256: authz::sha_of(&state.authz),
        authz_errors: state.parsed.errors,
        sasl_repos: access::sasl_repos(&access::repo_settings(env)?),
        max_rows: MAX_ROWS,
        max_bytes: MAX_BYTES,
        rows,
    })
}

// ------------------------------------------------------------------ apply

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Existing {
    #[default]
    Skip,
    /// Add the groups and, where there is none, the note. Passwords are never touched.
    Add,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyParams {
    pub node: String,
    pub text: String,
    pub passwd_sha256: String,
    pub authz_sha256: String,
    #[serde(default)]
    pub existing: Existing,
    #[serde(default)]
    pub skip_invalid: bool,
}

#[derive(Serialize)]
pub struct Created {
    pub line: usize,
    pub name: String,
    /// Shown this once.
    pub password: String,
    pub generated: bool,
    pub groups: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Touched {
    pub line: usize,
    pub name: String,
    /// `skipped`, `updated` or `unchanged`.
    pub action: &'static str,
    pub added_groups: Vec<String>,
    pub added_note: bool,
    pub disabled: bool,
}

#[derive(Serialize)]
pub struct ImportResult {
    pub created: Vec<Created>,
    pub existing: Vec<Touched>,
    pub skipped_invalid: Vec<usize>,
    pub skipped_duplicate: Vec<usize>,
    pub groups_created: Vec<String>,
    pub sasl_repos: Vec<String>,
}

/// A file as it was before the import.
struct Original {
    path: PathBuf,
    label: &'static str,
    bytes: Option<Vec<u8>>,
    backup: Option<String>,
}

impl Original {
    fn read(env: &Env, path: PathBuf, label: &'static str) -> NodeResult<Original> {
        let bytes = if env.node.exists(&path) { Some(env.node.read(&path)?) } else { None };
        Ok(Original { path, label, bytes, backup: None })
    }

    fn is_unchanged(&self, env: &Env) -> bool {
        match &self.bytes {
            Some(bytes) => env.node.read(&self.path).is_ok_and(|now| &now == bytes),
            None => !env.node.exists(&self.path),
        }
    }

    fn restore(&self, env: &Env) -> NodeResult<()> {
        if self.is_unchanged(env) {
            return Ok(());
        }
        match &self.bytes {
            Some(bytes) => env.node.write_atomic(&self.path, bytes)?,
            None => env.node.remove_file(&self.path)?,
        }
        if self.is_unchanged(env) {
            Ok(())
        } else {
            Err(CommandError::other(tr!("写回后内容仍然不一致")))
        }
    }
}

/// Put every file back and say in which state the node is now.
fn rolled_back(env: &Env, cause: CommandError, files: &[&Original]) -> CommandError {
    let failed: Vec<String> = files
        .iter()
        .filter_map(|f| {
            let e = f.restore(env).err()?;
            let backup = match &f.backup {
                Some(name) => tr!("，导入前的内容在备份 conf/{name}", name),
                None if f.bytes.is_some() => tr!("，导入前的内容在 conf 目录最新的备份里"),
                None => tr!("，导入前没有这个文件"),
            };
            Some(tr!("conf/{label} 没能恢复（{message}）{backup}", label = f.label, message = e.message, backup))
        })
        .collect();
    let state = if failed.is_empty() {
        tr!("所有文件已恢复到导入前的状态，没有创建任何账号。")
    } else {
        tr!("回滚也失败了，这些文件可能停在导入一半的状态，请手动检查：\n{names}", names = failed.join("\n"))
    };
    CommandError::with_kind(cause.kind, tr!("导入失败：{message}\n{state}", message = cause.message, state))
}

fn changed() -> CommandError {
    CommandError::with_kind(ErrorKind::AuthzChanged, tr!("账号或权限文件在预览之后被改过了。请重新预览，再导入。"))
}

pub fn apply(env: &Env, params: &ApplyParams) -> NodeResult<ImportResult> {
    let file = parse_file(&params.text)?;
    let settings = access::repo_settings(env)?;
    let guard = CONF_LOCK.lock().map_err(|_| CommandError::other(tr!("passwd 锁已损坏")))?;
    let state = state_of(env)?;
    if authz::sha_of(&state.passwd) != params.passwd_sha256 || authz::sha_of(&state.authz) != params.authz_sha256 {
        return Err(changed());
    }
    let judged = judge(&file, &state);
    let invalid: Vec<usize> = judged.iter().filter(|r| r.status == Status::Invalid).map(|r| r.line).collect();
    if !invalid.is_empty() && !params.skip_invalid {
        let shown: Vec<String> = invalid.iter().take(10).map(usize::to_string).collect();
        return Err(CommandError::with_kind(
            ErrorKind::InvalidValue,
            if invalid.len() > 10 {
                tr!("有 {n} 行无效（第 {names} 行等），没有导入任何账号", n = invalid.len(), names = crate::i18n::list(&shown))
            } else {
                tr!("有 {n} 行无效（第 {names} 行），没有导入任何账号", n = invalid.len(), names = crate::i18n::list(&shown))
            },
        ));
    }

    let mut passwd = state.passwd.clone();
    let mut created = Vec::new();
    let mut existing = Vec::new();
    // Group -> members to add, in file order.
    let mut members: Vec<(String, Vec<String>)> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    let mut join = |group: &str, name: &str| {
        let i = *at.entry(group.to_string()).or_insert_with(|| {
            members.push((group.to_string(), vec![]));
            members.len() - 1
        });
        members[i].1.push(name.to_string());
    };
    let mut new_notes: Vec<(String, String)> = Vec::new();
    for (row, judged) in file.rows.iter().zip(&judged) {
        match judged.status {
            Status::New => {
                let password = match &row.password {
                    Some(p) => p.clone(),
                    None => users::generate_password()?,
                };
                passwd = users::set_user(&passwd, &judged.name, Some(&password));
                judged.groups.iter().for_each(|g| join(g, &judged.name));
                if !judged.note.is_empty() {
                    new_notes.push((judged.name.clone(), judged.note.clone()));
                }
                created.push(Created {
                    line: row.line,
                    name: judged.name.clone(),
                    password,
                    generated: row.password.is_none(),
                    groups: judged.groups.clone(),
                });
            }
            Status::Existing => {
                let add = params.existing == Existing::Add;
                let added_groups = if add { judged.add_groups.clone() } else { vec![] };
                let added_note = add && judged.add_note;
                added_groups.iter().for_each(|g| join(g, &judged.name));
                if added_note {
                    new_notes.push((judged.name.clone(), judged.note.clone()));
                }
                let action = match (add, added_note || !added_groups.is_empty()) {
                    (false, _) => "skipped",
                    (true, true) => "updated",
                    (true, false) => "unchanged",
                };
                existing.push(Touched {
                    line: row.line,
                    name: judged.name.clone(),
                    action,
                    added_groups,
                    added_note,
                    disabled: judged.disabled,
                });
            }
            Status::Invalid | Status::Duplicate => {}
        }
    }

    // The new authz text, checked before anything is written.
    let base = if state.authz_exists { state.authz.as_str() } else { DEFAULT_AUTHZ };
    let groups_created = missing_groups(&state.parsed, members.iter().map(|(g, _)| g));
    let new_authz = if members.is_empty() {
        None
    } else {
        if !state.parsed.errors.is_empty() {
            return Err(CommandError::with_kind(ErrorKind::AuthzInvalid, tr!("权限文件 conf/authz 有错误，修好后才能把账号加进组")));
        }
        let mut text = base.to_string();
        for (group, names) in &members {
            let mut all = state.parsed.groups.iter().find(|g| &g.name == group).map(|g| g.members.clone()).unwrap_or_default();
            all.extend(names.iter().cloned());
            text = authz::set_group(&text, group, Some(&all));
        }
        Some(text)
    };

    let mut passwd_was = Original::read(env, env.passwd_path(), "passwd")?;
    let mut authz_was = Original::read(env, env.authz_path(), "authz")?;
    let mut notes_was = Original::read(env, notes::path_of(env), notes::NOTES_FILE)?;

    if !created.is_empty() {
        match users::write_passwd(env, &passwd) {
            Ok(backup) => passwd_was.backup = backup,
            Err(e) => return Err(rolled_back(env, e, &[&passwd_was])),
        }
    }
    if let Some(text) = &new_authz {
        // Lock-out is only refused when the file was not locked out before.
        let (names, disabled) = users::login_names(env).unwrap_or_default();
        let mut before = authz::parse(base);
        before.excluded = disabled;
        let check_lockout = !authz::nobody_writes(&before, &names);
        let sha = state.authz_exists.then(|| authz::sha_of(&state.authz));
        match authz::save_text_locked(env, text, SaveOptions { base_sha: sha.as_deref(), check_lockout }, &guard) {
            Ok(saved) => authz_was.backup = saved.backup,
            Err(e) => return Err(rolled_back(env, e, &[&authz_was, &passwd_was])),
        }
    }
    if !new_notes.is_empty() {
        if let Err(e) = write_notes(env, state, new_notes, &mut notes_was) {
            return Err(rolled_back(env, e, &[&notes_was, &authz_was, &passwd_was]));
        }
    }
    let lines = |status: Status| judged.iter().filter(|r| r.status == status).map(|r| r.line).collect();
    Ok(ImportResult {
        created,
        existing,
        skipped_invalid: invalid,
        skipped_duplicate: lines(Status::Duplicate),
        groups_created,
        sasl_repos: access::sasl_repos(&settings),
    })
}

fn write_notes(env: &Env, state: State, new: Vec<(String, String)>, was: &mut Original) -> NodeResult<()> {
    let mut file = state.notes;
    file.users.extend(new);
    let path: &Path = &notes::path_of(env);
    was.backup = authz::backup_file(env, path, NOTES_BACKUP_PREFIX, authz::BACKUPS_KEPT)?;
    notes::write_json(env, path, &file, state.notes_damaged)
}
