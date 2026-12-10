// Drives the real TZip desktop window through the WebView2 DevTools protocol (Windows only).
// Usage: node scripts/e2e-gui.mjs <path-to-tzip-desktop.exe> <work-dir>
// It starts the app with remote debugging enabled, simulates a file drop, creates an archive, opens it,
// selects entries, extracts them and verifies the result on disk.
import { spawn } from "node:child_process";
import { mkdirSync, writeFileSync, readFileSync, existsSync, rmSync, readdirSync } from "node:fs";
import { join } from "node:path";

const [exe, work] = process.argv.slice(2);
if (!exe || !work) throw new Error("usage: node scripts/e2e-gui.mjs <tzip-desktop.exe> <work-dir>");
const PORT = 9333;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

rmSync(work, { recursive: true, force: true });
const src = join(work, "Tài liệu");
mkdirSync(join(src, "ảnh"), { recursive: true });
writeFileSync(join(src, "báo cáo.txt"), "nội dung báo cáo\n".repeat(1000));
writeFileSync(join(src, "ảnh", "a.bin"), Buffer.alloc(1_500_000, 7));
writeFileSync(join(src, "ảnh", "b.txt"), "bbb");
writeFileSync(join(src, "readme.md"), "# readme");
const outZip = join(work, "kết quả.zip");
const dest = join(work, "giải nén");

const app = spawn(exe, [], { env: { ...process.env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}` }, stdio: "ignore" });
let failed = false;
const check = (cond, msg) => {
  console.log(`${cond ? "PASS" : "FAIL"}: ${msg}`);
  if (!cond) failed = true;
};

async function connect() {
  for (let i = 0; i < 60; i++) {
    try {
      const pages = await (await fetch(`http://127.0.0.1:${PORT}/json`)).json();
      const page = pages.find((p) => p.type === "page");
      if (page) return page.webSocketDebuggerUrl;
    } catch { /* not ready */ }
    await sleep(500);
  }
  throw new Error("DevTools endpoint not available");
}

const ws = new WebSocket(await connect());
await new Promise((r) => (ws.onopen = r));
let id = 0;
const pending = new Map();
ws.onmessage = (m) => {
  const d = JSON.parse(m.data);
  if (d.id && pending.has(d.id)) pending.get(d.id)(d);
};
const send = (method, params = {}) => new Promise((res) => { const i = ++id; pending.set(i, res); ws.send(JSON.stringify({ id: i, method, params })); });
const js = async (expression) => {
  const r = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
  if (r.result?.exceptionDetails) throw new Error(JSON.stringify(r.result.exceptionDetails.exception?.description ?? r.result.exceptionDetails));
  return r.result?.result?.value;
};
const waitFor = async (expr, what, timeout = 30000) => {
  const t0 = Date.now();
  while (Date.now() - t0 < timeout) {
    if (await js(`!!(${expr})`)) return true;
    await sleep(200);
  }
  check(false, `timeout waiting for ${what}`);
  return false;
};
const click = (text) => js(`(() => { const scope=document.querySelector('dialog[open]')||document; const b=[...scope.querySelectorAll('button')].find(x=>x.textContent.trim().includes(${JSON.stringify(text)}) && !x.disabled); if(!b) return false; b.click(); return true; })()`);
const setValue = (selector, value) => js(`(() => { const el=document.querySelector(${JSON.stringify(selector)}); if(!el) return false; const set=Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set; set.call(el, ${JSON.stringify(value)}); el.dispatchEvent(new Event('input',{bubbles:true})); return true; })()`);
const shot = async (name) => {
  if (!process.env.E2E_SHOT_DIR) return;
  const r = await send("Page.captureScreenshot", { format: "png" });
  mkdirSync(process.env.E2E_SHOT_DIR, { recursive: true });
  writeFileSync(join(process.env.E2E_SHOT_DIR, name), Buffer.from(r.result.data, "base64"));
};
const emitDrop = (paths) => js(`window.__TAURI_INTERNALS__.invoke('plugin:event|emit', { event: 'tauri://drag-drop', payload: { paths: ${JSON.stringify(paths)}, position: {x:10,y:10} } }).then(()=>true)`);

try {
  await waitFor(`document.body.innerText.includes('Kéo thả')`, "home screen");
  check(true, "app started and UI rendered");

  // right-click menu settings dialog (rendering only; nothing is written to the registry here)
  check(await click("Menu chuột phải"), "context menu settings dialog opens");
  await waitFor(`document.querySelectorAll('dialog[open] input[type=checkbox]').length >= 11`, "settings checkboxes");
  check(await js(`document.querySelector('dialog[open]').innerText.includes('Giải nén tại đây') && document.querySelector('dialog[open]').innerText.includes('Nén thành .zip')`), "compress and extract entries are listed");
  await shot("shell-dialog.png");
  await click("Đóng");

  await emitDrop([src]);
  await waitFor(`document.querySelector('.source-list')`, "dropped source list");
  check((await js(`document.querySelector('.source-name').textContent`)) === "Tài liệu", "dropped folder appears in the source list");

  check(await click("Tạo archive"), "create dialog opens");
  await waitFor(`document.querySelector('#create-output') && document.querySelector('#create-output').value.endsWith('.zip')`, "suggested output path");
  await shot("create-dialog.png");
  await setValue("#create-output", outZip);
  check(await click("Bắt đầu"), "create started");
  await waitFor(`document.body.innerText.includes('Đã tạo archive')`, "create result dialog", 60000);
  check(existsSync(outZip), "zip file exists on disk");
  await click("Đóng");

  await click("Xóa tất cả");
  await emitDrop([outZip]);
  await waitFor(`document.querySelector('.archive-view')`, "archive viewer");
  const rows = await js(`document.querySelectorAll('.arow[role=option]').length`);
  check(rows >= 5, `archive viewer lists entries (${rows} visible rows)`);
  check(await js(`document.body.innerText.includes('báo cáo.txt')`), "unicode names displayed");

  await js(`[...document.querySelectorAll('.arow[role=option]')].find(r=>r.textContent.includes('readme.md')).click()`);
  await sleep(300);
  check(await js(`!!document.querySelector('aside.detail') && document.querySelector('aside.detail').innerText.includes('readme.md')`), "entry details shown");

  await shot("archive-view.png");
  check(await click("Kiểm tra"), "test started");
  await waitFor(`document.body.innerText.includes('Archive nguyên vẹn')`, "test result");
  await click("Đóng");

  check(await click("Giải nén"), "extract dialog opens");
  await waitFor(`document.querySelector('.preview')`, "extract preview");
  await shot("extract-dialog.png");
  check(await js(`document.querySelector('.preview').innerText.includes('1 mục')`), "preview lists exactly the selected entry");
  await setValue(`input[aria-label="Thư mục đích"]`, dest);
  check(await click("Bắt đầu"), "extract started");
  await waitFor(`document.body.innerText.includes('Giải nén hoàn tất')`, "extract result", 60000);
  check(existsSync(join(dest, "Tài liệu", "readme.md")), "selected file was extracted");
  check(!existsSync(join(dest, "Tài liệu", "báo cáo.txt")), "unselected files were not extracted");
  check(readFileSync(join(dest, "Tài liệu", "readme.md"), "utf8") === "# readme", "extracted content is correct");
  await click("Đóng");

  check(await click("Giải nén"), "second extract dialog opens");
  await waitFor(`document.querySelector('.preview')`, "second preview");
  await js(`[...document.querySelectorAll('input[type=radio]')].find(r=>r.closest('label').textContent.includes('Toàn bộ')).click()`);
  await setValue(`input[aria-label="Thư mục đích"]`, join(work, "đầy đủ"));
  await click("Bắt đầu");
  await waitFor(`document.body.innerText.includes('Giải nén hoàn tất')`, "full extract result", 60000);
  const names = readdirSync(join(work, "đầy đủ", "Tài liệu"));
  check(names.includes("báo cáo.txt") && names.includes("ảnh"), "full extraction restored the folder structure");
  await click("Đóng");

  // conflict prompt ("ask") on a second extraction into the same folder
  check(await click("Giải nén"), "third extract dialog opens");
  await waitFor(`document.querySelector('.preview')`, "third preview");
  await js(`[...document.querySelectorAll('input[type=radio]')].find(r=>r.closest('label').textContent.includes('Toàn bộ')).click()`);
  await setValue(`input[aria-label="Thư mục đích"]`, join(work, "đầy đủ"));
  await click("Bắt đầu");
  await waitFor(`document.body.innerText.includes('Tệp đã tồn tại')`, "conflict prompt");
  check(true, "conflict prompt shown when files already exist");
  await shot("conflict-dialog.png");
  await click("Bỏ qua tất cả");
  await waitFor(`document.body.innerText.includes('Giải nén hoàn tất') && document.body.innerText.includes('Đã bỏ qua')`, "result with skipped list", 60000);
  check(true, "skipped files are reported after choosing Skip all");
  await click("Đóng");

  // encrypted ZIP: create with a password, then test it with a wrong and a right password
  await click("Xóa tất cả");
  await js(`[...document.querySelectorAll('.tabs button')][0].click()`);
  await emitDrop([join(src, "readme.md")]);
  await waitFor(`document.querySelector('.source-list')`, "source for encrypted zip");
  const encZip = join(work, "bí mật.zip");
  await click("Tạo archive");
  await waitFor(`document.querySelector('#create-output') && document.querySelector('#create-output').value.endsWith('.zip')`, "create dialog 2");
  await setValue("#create-output", encZip);
  await setValue(`dialog[open] input[type=password]`, "mật khẩu 123");
  await sleep(300);
  await js(`(() => { const inputs=[...document.querySelectorAll('dialog[open] input[type=password]')]; const set=Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set; inputs.forEach(i=>{set.call(i,'mật khẩu 123'); i.dispatchEvent(new Event('input',{bubbles:true}));}); return inputs.length; })()`);
  await click("Bắt đầu");
  await waitFor(`document.body.innerText.includes('Đã tạo archive')`, "encrypted create result");
  check(existsSync(encZip), "encrypted zip created");
  check(!readFileSync(encZip).includes(Buffer.from("# readme")), "plaintext is not visible inside the encrypted zip");
  await click("Đóng");
  await click("Xóa tất cả");
  await emitDrop([encZip]);
  await waitFor(`document.querySelector('.archive-view')`, "encrypted archive viewer");
  check(await js(`document.body.innerText.includes('Đã mã hóa')`), "encrypted badge shown");
  await click("Kiểm tra");
  await waitFor(`document.querySelector('dialog[open] input[type=password]')`, "password prompt");
  check(true, "password prompt shown for encrypted archive");
  await setValue(`dialog[open] input[type=password]`, "sai mật khẩu");
  await click("OK");
  await waitFor(`document.body.innerText.includes('Mật khẩu không đúng')`, "wrong password message");
  check(true, "wrong password is reported and can be retried");
  await setValue(`dialog[open] input[type=password]`, "mật khẩu 123");
  await click("OK");
  await waitFor(`document.body.innerText.includes('Archive nguyên vẹn')`, "test passes with right password");
  check(true, "correct password verifies the archive");
  await click("Đóng");
} catch (e) {
  console.error(e);
  failed = true;
} finally {
  ws.close();
  app.kill();
}
process.exit(failed ? 1 : 0);
