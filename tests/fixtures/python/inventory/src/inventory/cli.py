import argparse
import json
import pathlib
import sys

import greeting

from .store import opened


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(prog="inventory", description="Keeps parts in a database.")
    parser.add_argument("--db", default="parts.db")
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("load", help="read a CSV file").add_argument("file", type=pathlib.Path)
    commands.add_parser("list", help="show all parts").add_argument("--json", action="store_true")
    commands.add_parser("hello")
    args = parser.parse_args(argv)
    if args.command == "hello":
        print(greeting.greet("parts"))
        return 0
    with opened(args.db) as store:
        if args.command == "load":
            try:
                print(f"{store.load(args.file)} parts")
            except OSError as e:
                print(f"inventory: {e.filename}: {e.strerror}", file=sys.stderr)
                return 1
        elif args.json:
            json.dump([vars(p) for p in store], sys.stdout)
            print()
        else:
            for p in store:
                print(f"{p.count:4} x {p.name:<12} {p.grams:8.2f} g")
            print(f"total {store.weight():.2f} g")
    return 0
