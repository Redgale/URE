"""Makes the files of URE's Python package from what `make install` left: pack.py INSTALLED BUILD PIP_WHEEL PIP_PATCH PIP_CONF WHEELS OUT"""
import base64, hashlib, importlib.util, json, marshal, pathlib, pprint, re, runpy, shutil, subprocess, sys, zipfile

installed, build, pip_wheel, pip_patch, pip_conf, wheels, out = map(pathlib.Path, sys.argv[1:])
lib = out / "usr/lib/python3.15"
# Needs a window system, or the files of the build.
LEFT_OUT = {"__pycache__", "config-3.15-wasm32-wasi", "idlelib", "tkinter", "turtledemo", "turtle.py", "test", "tests", "site-packages"}
# Looks into other processes, which URE has no call for.
LEFT_OUT |= {"sampling"}
shutil.copytree(installed / "usr/lib/python3.15", lib, ignore=lambda d, names: [n for n in names if n in LEFT_OUT])
shutil.copytree(installed / "usr/include/python3.15", out / "usr/include/python3.15")

# Python takes this folder as the sign that it is installed.
(lib / "lib-dynload").mkdir(exist_ok=True)
(lib / "lib-dynload/README.txt").write_text("Compiled modules of Python itself go here. In URE they are all part of the program.\n")

# What building extensions asks for: the compiler in URE instead of the one here. Python is a WASI program, and so are they.
DRIVER = {
    "CC": "cc --target=wasm32-wasip1", "CXX": "c++ --target=wasm32-wasip1", "LINKCC": "cc --target=wasm32-wasip1", "AR": "ar", "RANLIB": "ranlib", "READELF": "readelf", "CCSHARED": "-fPIC", "LDSHARED": "cc --target=wasm32-wasip1 -shared", "BLDSHARED": "cc --target=wasm32-wasip1 -shared", "LDCXXSHARED": "c++ --target=wasm32-wasip1 -shared",
    "BASECFLAGS": "-fno-strict-overflow -Wsign-compare", "OPT": "-DNDEBUG -O2 -Wall", "CFLAGS": "-fno-strict-overflow -Wsign-compare -DNDEBUG -O2 -Wall", "PY_CFLAGS": "-fno-strict-overflow -Wsign-compare -DNDEBUG -O2 -Wall",
    "LDFLAGS": "", "PY_LDFLAGS": "", "CPPFLAGS": "", "PY_CPPFLAGS": "", "CONFIGURE_CFLAGS": "", "CONFIGURE_LDFLAGS": "", "CONFIGURE_CPPFLAGS": "", "CONFIG_ARGS": "", "BUILDPYTHON": "python3.15", "HOSTRUNNER": "",
}
neutral = lambda v: v.replace(str(build), "/usr/src/python3.15") if isinstance(v, str) else v
data = next(lib.glob("_sysconfigdata_*.py"))
values = runpy.run_path(str(data))["build_time_vars"]
values = {k: neutral(v) for k, v in values.items()} | DRIVER
data.write_text("# system configuration generated and used by the sysconfig module\nbuild_time_vars = " + pprint.pformat(values, width=160) + "\n")
next(lib.glob("_sysconfig_vars_*.json")).write_text(json.dumps(values, indent=2))
details = lib / "build-details.json"
details.write_text(neutral(details.read_text()).replace("/usr/bin/python3.15.wasm", "/usr/bin/python3.15"))
left = [str(p) for p in out.rglob("*") if p.is_file() and str(build).encode() in p.read_bytes()]
assert not left, f"these files name folders of this computer: {left}"

# pip with the explanations from pip.patch. One archive serves as the pip of this Python and for new environments. It also has the compiled code,
# next to the source as zipimport wants it; ensurepip puts that where it belongs in a folder.
work = out / "pip"
with zipfile.ZipFile(pip_wheel) as z: z.extractall(work)
subprocess.run(["patch", "--quiet", "-p1", "-d", work, "-i", pip_patch.resolve()], check=True)
digest = lambda b: "sha256=" + base64.urlsafe_b64encode(hashlib.sha256(b).digest()).decode().rstrip("=") + "," + str(len(b))
name = lambda p: p.relative_to(work).as_posix()
record = next(work.glob("*.dist-info")) / "RECORD"
files = sorted(p for p in work.rglob("*") if p.is_file())
record.write_text("".join(f"{name(p)},{digest(p.read_bytes())}\n" for p in files if p != record) + f"{name(record)},,\n")
bundled = lib / "ensurepip/_bundled"
for old in bundled.glob("pip-*.whl"): old.unlink()
with zipfile.ZipFile(bundled / pip_wheel.name, "w") as z:
    put = lambda n, b: z.writestr(zipfile.ZipInfo(n, (1980, 1, 1, 0, 0, 0)), b)
    for p in files:
        source = p.read_bytes()
        put(name(p), source)
        if p.suffix == ".py":
            code = compile(source, f"/{(bundled / pip_wheel.name).relative_to(out)}/{name(p)}", "exec", dont_inherit=True, optimize=0)
            # The flag says that nobody needs to compare it with the source.
            put(name(p) + "c", importlib.util.MAGIC_NUMBER + (1).to_bytes(4, "little") + importlib.util.source_hash(source) + marshal.dumps(code))
shutil.rmtree(work)
(lib / "site-packages").mkdir()
(lib / "site-packages/ure-pip.pth").write_text(f"../ensurepip/_bundled/{pip_wheel.name}\n")
bin = out / "usr/bin"
bin.mkdir()
for n in ("pip", "pip3", "pip3.15"): (bin / n).write_text("#!/usr/bin/python3.15\nimport sys\nfrom pip._internal.cli.main import main\nif __name__ == '__main__':\n    sys.exit(main())\n")
for n in ("pydoc3", "pydoc3.15"): (bin / n).write_text(re.sub(r"\A#!.*", "#!/usr/bin/python3.15", (installed / "usr/bin/pydoc3.15").read_text()))

(out / "usr/share/pip").mkdir(parents=True)
shutil.copy(pip_conf, out / "usr/share/pip/pip.conf")
shutil.copytree(wheels, out / "usr/share/python-wheels")
