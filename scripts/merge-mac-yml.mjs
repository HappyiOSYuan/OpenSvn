// Merge the per-architecture latest-mac-*.yml files of a release into one latest-mac.yml.
// Usage: node scripts/merge-mac-yml.mjs <out.yml> <in1.yml> [<in2.yml> ...]
import { readFileSync, writeFileSync } from "node:fs";
import { mergeUpdateYmls, parseUpdateYml, serializeUpdateYml } from "../electron/updateLogic.ts";

const [out, ...inputs] = process.argv.slice(2);
if (!out || inputs.length === 0) {
  console.error("usage: merge-mac-yml.mjs <out.yml> <in.yml>...");
  process.exit(2);
}
const merged = mergeUpdateYmls(inputs.map((f) => parseUpdateYml(readFileSync(f, "utf8"))));
writeFileSync(out, serializeUpdateYml(merged));
console.log(`merged ${inputs.length} files into ${out}: ${merged.files.map((f) => f.url).join(", ")}`);
