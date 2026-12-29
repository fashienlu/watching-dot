"""Package a CI-only candidate from a real WinUI output; independent private audit before release."""
import hashlib, json, os, pathlib, re, shutil, stat, struct, sys, zipfile
P = pathlib.Path
root, output, receipt = map(P, sys.argv[1:])
receipt.mkdir()
required = {"WatchingDot.exe", "WatchingDot.dll", "WatchingDot.deps.json", "WatchingDot.runtimeconfig.json", "WatchingDot.pri", "backend/watching-dot.exe", "backend/wd-desktop-host.exe", "Microsoft.UI.Xaml.dll"}
def sha(p): return hashlib.file_digest(p.open("rb"), "sha256").hexdigest()
def pe(p):
    with p.open("rb") as f:
        if f.read(2) != b"MZ": return False
        f.seek(60); off = struct.unpack("<I",f.read(4))[0]; f.seek(off)
        return f.read(6) == b"PE\0\0\x64\x86"
present = {p.relative_to(root).as_posix() for p in root.rglob("*") if p.is_file()}
missing={name for name in required if name.lower() not in {p.lower() for p in present}}
if missing: raise SystemExit("Missing actual WinUI publish files: " + str(missing))
for name in required:
    if name.endswith(".exe") and not pe(root/name): raise SystemExit("Non-x64 executable: " + name)
if not any(p.endswith(".xbf") for p in present): raise SystemExit("XAML resources missing")
if sha(root/"Microsoft.Windows.SDK.NET.dll") != "0ec371d93798852e36461c8adddbeadce0f963a04752f0b64e54fe19c1c834a7" or sha(root/"WinRT.Runtime.dll") != "bcf3a14e8712a90837fc5c0d8c8a24696af2bd7f74e9767597ec81ededfb23db": raise SystemExit("Windows SDK runtime version changed; license review required")
# Stable v69 retains its fixed digest; new CI candidates provide the rebuilt backend digest and immutable version together.
candidate_digest = os.environ.get("WD_CANDIDATE_BACKEND_SHA")
candidate_version = os.environ.get("WD_CANDIDATE_VERSION")
if (candidate_digest is None) != (candidate_version is None): raise SystemExit("Incomplete candidate backend proof")
if candidate_digest is not None and (not re.fullmatch(r"[a-f0-9]{64}", candidate_digest) or candidate_version != "0.7.46-preview"): raise SystemExit("Invalid candidate backend proof")
expected_backend = candidate_digest or "7efde7442c6ffca08195121d4ce992b992a759dd13179fc1a86be016f7d9e945"
if sha(root/"backend/watching-dot.exe") != expected_backend: raise SystemExit("Backend changed")
# Source is the already public v69 tag; CI does not receive any private config or denylist.
shutil.copytree("third-party-notices", root/"notices/public-v69")
setup = root/"setup"; setup.mkdir()
for name in ("Configure-PublicEnrollment.ps1", "README-PUBLIC.md"):
    shutil.copy2(P(__file__).with_name(name), setup/name)
assets = json.loads(P("windows/windows-desktop/obj/project.assets.json").read_text(encoding="utf-8-sig"))
nugets = [P(p) for p in assets["packageFolders"]]
shutil.copytree(P(__file__).with_name("licenses"),root/"notices/windows-sdk")
licenses = []
packages=dict(assets["libraries"])
for framework in assets.get("project",{}).get("frameworks",{}).values():
    for dep in framework.get("downloadDependencies",[]):
        raw=dep["version"]
        version=raw.strip("[]")
        if "," in version:
            lo,hi=(x.strip() for x in version.split(",",1))
            if not raw.startswith("[") or not raw.endswith("]") or lo!=hi: raise SystemExit("Unresolved runtime range: "+dep["name"]+" "+raw)
            version=lo
        packages.setdefault(dep["name"]+"/"+version,{"type":"package","path":dep["name"].lower()+"/"+version})
for key, meta in packages.items():
    if meta.get("type") != "package": continue
    path = meta["path"]; cache = next((n/path for n in nugets if (n/path).is_dir()), None)
    if cache is None: raise SystemExit("Package location not found: "+key)
    found=[]
    for p in cache.iterdir():
        if p.is_file() and re.search(r"(?i)(license|notice|copying|copyright|thirdparty)",p.name):
            dest=root/"notices/windows-runtime"/path/p.name
            dest.parent.mkdir(parents=True,exist_ok=True)
            shutil.copy2(p,dest); found.append({"name":p.name,"sha256":sha(dest)})
    licenses.append({"package":key,"notices":found})
(root/"notices/windows-runtime").mkdir(parents=True,exist_ok=True)
(root/"notices/windows-runtime/resolved-packages.json").write_text(json.dumps(licenses,indent=2),encoding="utf-8")
entries=[]; seen=set()
for p in root.rglob("*"):
    if p.is_symlink() or getattr(p.lstat(),"st_file_attributes",0)&stat.FILE_ATTRIBUTE_REPARSE_POINT: raise SystemExit("Link in publish tree")
    if not p.is_file(): continue
    name=p.relative_to(root).as_posix()
    if name.lower() in seen or len(name)>240 or any(x in {"",".",".."} or re.search(r'[<>:"\\|?*\x00-\x1f]',x) or x.endswith((" ",".")) or re.fullmatch(r"(?i:CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])",x.split(".")[0]) for x in name.split("/")): raise SystemExit("Unsafe path")
    seen.add(name.lower())
    if p.suffix.lower() in {".pfx",".pem",".key",".log",".pdb",".sqlite3"} or p.name.lower() in {"desktop-backend.json","mobile-peer.json","public-enrollment.json","auth.json","release-approved.txt"}: raise SystemExit("Unexpected private/config/debug artifact: "+name)
    entries.append({"path":name,"bytes":p.stat().st_size,"sha256":sha(p)})
if len(entries)>4000 or sum(x["bytes"] for x in entries)>2*1024**3: raise SystemExit("Package too large")
manifest={"schema":1,"product":"WatchingDotPublic","version":candidate_version or "0.7.45-preview","arch":"win-x64","files":sorted(entries,key=lambda x:x["path"])}
with zipfile.ZipFile(output,"x",zipfile.ZIP_DEFLATED,compresslevel=6) as z:
    z.writestr("package-manifest.json",json.dumps(manifest,indent=2))
    for e in entries: z.write(root/e["path"],"payload/"+e["path"])
with zipfile.ZipFile(output) as z:
    for e in entries:
        with z.open("payload/"+e["path"]) as f:
            if hashlib.file_digest(f,"sha256").hexdigest()!=e["sha256"]: raise SystemExit("ZIP byte mismatch")
(receipt/"CI-BUILD.json").write_text(json.dumps({"status":"CI_CANDIDATE_PENDING_INDEPENDENT_RELEASE_AUDIT","commit":os.getenv("GITHUB_SHA"),"base":"61fdae65be5935bfa94f08cb0d78a9c4d8b3a0ab","payloadsha256":sha(output),"files":entries,"resolved_packages":licenses},indent=2),encoding="utf-8")
