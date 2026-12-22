import assert from "node:assert/strict";
import { test } from "node:test";
import { CloseIntent, installAtQuit } from "./closeIntent.ts";

test("closing the window, then discard: only the window closes", () => {
  const c = new CloseIntent();
  c.windowClosing();
  assert.equal(c.answer(true), "close");
});

test("quit, then discard or save: the quit goes on", () => {
  const c = new CloseIntent();
  c.quitRequested();
  c.windowClosing();
  assert.equal(c.answer(true), "quit");
});

test("quit, stay, then close the window: not a quit", () => {
  const c = new CloseIntent();
  c.quitRequested();
  c.windowClosing();
  assert.equal(c.answer(false), null);
  c.windowClosing();
  assert.equal(c.answer(true), "close");
});

test("a refused reload reloads", () => {
  assert.equal(new CloseIntent().answer(true), "reload");
  const c = new CloseIntent();
  c.windowClosing();
  c.windowClosed();
  assert.equal(c.answer(true), "reload");
});

test("install at quit", () => {
  const base = { requested: false, started: false, ready: true, onQuit: false, busy: false };
  assert.equal(installAtQuit(base), null);
  assert.equal(installAtQuit({ ...base, requested: true }), "relaunch");
  assert.equal(installAtQuit({ ...base, requested: true, busy: true }), "relaunch");
  assert.equal(installAtQuit({ ...base, onQuit: true }), "quiet");
  assert.equal(installAtQuit({ ...base, onQuit: true, busy: true }), null);
  assert.equal(installAtQuit({ ...base, requested: true, started: true }), null);
  assert.equal(installAtQuit({ ...base, requested: true, ready: false }), null);
});
