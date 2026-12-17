import json
import pathlib
import subprocess
import sys

from inventory.cli import main

CSV = pathlib.Path(__file__).parent.parent / "parts.csv"


def test_load_and_list(tmp_path, monkeypatch, capsys):
    monkeypatch.chdir(tmp_path)
    assert main(["load", str(CSV)]) == 0
    assert main(["list"]) == 0
    out = capsys.readouterr().out.splitlines()
    assert out[0] == "3 parts"
    assert out[-1] == "total 1124.00 g"


def test_missing_file(tmp_path, capsys):
    assert main(["--db", str(tmp_path / "x.db"), "load", "none.csv"]) == 1
    assert capsys.readouterr().err == "inventory: none.csv: No such file or directory\n"


def test_as_a_program(tmp_path):
    run = lambda *a: subprocess.run([sys.executable, "-c", "import sys, inventory.cli as c; sys.exit(c.main())", *a], cwd=tmp_path, capture_output=True, text=True)
    assert run("load", str(CSV)).stdout == "3 parts\n"
    assert [p["name"] for p in json.loads(run("list", "--json").stdout)] == ["bolt", "nut", "plate, größe 3"]
    assert run("nonsense").returncode == 2


def test_hello(capsys):
    main(["hello"])
    assert capsys.readouterr().out == "Hello, parts!\n"
