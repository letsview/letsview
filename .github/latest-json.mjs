// 앱 안 업데이트가 읽는 latest.json 을 만든다.
//   node .github/latest-json.mjs <파일 폴더> <버전> <받는 주소 앞부분> <바뀐 점 파일>
// 폴더의 .deb · -setup.exe 와 그 서명(.sig)을 쓴다. 앱에 든 공개 키로 서명을 먼저 확인한다 —
// 키가 어긋난 채 나가면 받은 쪽이 업데이트할 수 없으므로 여기서 멈춘다.
import { createHash, createPublicKey, verify } from "node:crypto";
import { readdirSync, readFileSync, writeFileSync } from "node:fs";

const [dir, version, base, notesFile] = process.argv.slice(2);
const pubkey = JSON.parse(readFileSync(new URL("../src-tauri/tauri.conf.json", import.meta.url), "utf8")).plugins.updater.pubkey;
const fail = (m) => { console.error(`::error::${m}`); process.exit(1); };
const b64 = (s) => Buffer.from(s, "base64");
// minisign: 알고리즘 2 + 키 번호 8 + 공개 키 32 (서명은 64). 두 파일 모두 통째로 base64 로 싸여 있다
const pub = b64(b64(pubkey).toString().trim().split("\n")[1]);
const key = createPublicKey({ key: Buffer.concat([Buffer.from("302a300506032b6570032100", "hex"), pub.subarray(10)]), format: "der", type: "spki" });
function check(file, sigText) {
  const [, sigLine, comment, global] = b64(sigText).toString().trim().split("\n");
  const sig = b64(sigLine), note = comment.replace(/^trusted comment: /, "");
  if (!sig.subarray(2, 10).equals(pub.subarray(2, 10))) fail(`${file}: 앱의 공개 키와 다른 키로 서명됨`);
  const data = readFileSync(`${dir}/${file}`);
  const body = sig.subarray(0, 2).toString() === "ED" ? createHash("blake2b512").update(data).digest() : data;
  if (!verify(null, body, key, sig.subarray(10))) fail(`${file}: 서명이 파일과 맞지 않음`);
  if (!verify(null, Buffer.concat([sig.subarray(10), Buffer.from(note)]), key, b64(global))) fail(`${file}: 서명 설명이 맞지 않음`);
  if (!note.split("\t").some((x) => x.endsWith(`:${version}`))) fail(`${file}: 서명에 버전 ${version} 이 없음 (${note})`);
}

const platforms = {};
for (const [end, names] of [[".deb", ["linux-x86_64-deb", "linux-x86_64"]], ["-setup.exe", ["windows-x86_64-nsis", "windows-x86_64"]]]) {
  const file = readdirSync(dir).find((f) => f.endsWith(end));
  if (!file) continue; // Windows 빌드가 실패하면 리눅스만
  const signature = readFileSync(`${dir}/${file}.sig`, "utf8").trim();
  check(file, signature);
  for (const n of names) platforms[n] = { signature, url: `${base}/${encodeURIComponent(file)}` };
}
if (!platforms["linux-x86_64"]) fail("deb 가 없음");
writeFileSync(`${dir}/latest.json`, JSON.stringify({ version, notes: readFileSync(notesFile, "utf8").trim(), pub_date: new Date().toISOString(), platforms }, null, 2));
console.log(`latest.json ${version}: ${Object.keys(platforms).join(", ")}`);
