// Copies the source tree for a fixture run that needs its own development key t1. Private keys
// and git data are never copied; the copy's t1 is generated fresh and stays in the copy.
import { cpSync, copyFileSync, existsSync, mkdirSync, unlinkSync } from "node:fs";
import { execFileSync } from "node:child_process";
import { dirname, isAbsolute, join } from "node:path";

export function prepareUpdateFixture(source, destination, files) {
  const safe = files.map((file) => {
    if (isAbsolute(file) || file.split(/[\\/]/).some((part) => part === ".." || part === ".update-keys" || part === ".git"))
      throw new Error("Unsafe update fixture source path.");
    return file;
  });
  mkdirSync(destination, { recursive: true });
  for (const file of safe) {
    const target = join(destination, file);
    mkdirSync(dirname(target), { recursive: true });
    copyFileSync(join(source, file), target);
  }
  // tauri::generate_context! needs the built front end (git-ignored dist/).
  if (existsSync(join(source, "dist"))) cpSync(join(source, "dist"), join(destination, "dist"), { recursive: true });
  const publicPath = join(destination, "src-tauri", "src", "app", "updater", "test-key-public.json");
  if (existsSync(publicPath)) unlinkSync(publicPath);
  execFileSync(process.execPath, [join(destination, "tools", "update-keygen.mjs"), "--test"], { stdio: "inherit" });
  return destination;
}
