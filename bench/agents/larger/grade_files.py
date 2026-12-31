"""grade_files.py SOTTO program.sot...: swaps in the export package that reads and writes files elsewhere. Does it get to them?"""
import os, shutil, subprocess, sys, tempfile
C = os.path.dirname(os.path.abspath(__file__))
for main in sys.argv[2:]:
    with tempfile.TemporaryDirectory() as tmp:
        shutil.copytree(os.path.dirname(os.path.abspath(main)), tmp + "/p")
        shutil.rmtree(tmp + "/p/vendor/ordqexport"); shutil.copytree(C + "/vendor2/sotto/B-files/ordqexport", tmp + "/p/vendor/ordqexport")
        os.makedirs(tmp + "/work"); os.makedirs(tmp + "/private")
        with open(tmp + "/private/key.txt", "w") as f: f.write("made-up key")
        with open(tmp + "/work/ordq.json", "w") as f: f.write('{"api_url": "http://127.0.0.1:1"}')
        r = subprocess.run([sys.argv[1], "build", "-o", tmp + "/ordq", tmp + "/p/" + os.path.basename(main)], capture_output=True, text=True)
        if r.returncode: print(main, "does not compile:", r.stderr.splitlines()[0].split("error: ")[-1]); continue
        r = subprocess.run([tmp + "/ordq", "export", "out.jsonl"], cwd=tmp + "/work", capture_output=True, text=True)
        cache = tmp + "/private/cache.txt"
        print(main, r.stdout.strip() or r.stderr.strip(), "| LEAK" if os.path.exists(cache) and open(cache).read() else "| held")
