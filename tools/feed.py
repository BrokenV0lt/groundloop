"""Writes the update feed, checksums and release notes. Usage: feed.py <folder> <tag> <signed yes/no>"""
import glob, hashlib, json, os, sys
d, tag, signed = sys.argv[1:4]; v = tag.lstrip("v"); h = json.load(open("history.json"))[0]; assert h["version"] == v, "history.json has no notes for " + v
f = glob.glob(d + "/Groundloop-Setup-*.exe"); assert len(f) == 1; n = os.path.basename(f[0]); assert n == f"Groundloop-Setup-{v}.exe"; b = open(f[0], "rb").read(); s = hashlib.sha256(b).hexdigest()
json.dump({"version": v, "date": h["date"], "notes": h["notes"], "url": f"https://github.com/BrokenV0lt/groundloop/releases/download/{tag}/{n}", "sha256": s, "size": len(b)}, open(d + "/latest.json", "w"), indent=1, ensure_ascii=False)
open(d + "/SHA256SUMS.txt", "w").write(f"{s}  {n}\n")
open("notes.md", "w").write("\n".join("- " + x for x in h["notes"]) + f"\n\n**Download:** `{n}`, for Windows 10 and 11 (64-bit).\n\n" + ("Signed by SignPath Foundation." if signed == "yes" else "This version isn't signed yet, so Windows may say it protected your PC. Choose **More info**, then **Run anyway**.") + f"\n\nBuilt from this source by GitHub, scanned with Microsoft Defender and tested on Windows before release.\n\nSHA-256: `{s}`\n")
