"""常驻推理回归测试。仅在临时用户目录内写配置，输入固定测试串。
许可证：GPL-3.0-or-later
"""
import argparse
import json
import os
from pathlib import Path
import struct
import subprocess
import time
import tempfile
from contextlib import contextmanager


def studio(exe, env, op, **args):
    data = json.dumps(dict(op=op, **args)).encode()
    proc = subprocess.run([exe, "--studio"], input=data, capture_output=True,
                          env=env, check=True, timeout=60)
    return json.loads(proc.stdout)


@contextmanager
def session(exe, env, personal=False):
    args = [exe, "--panel", "--preferences", "--personal"] if personal else [exe]
    with subprocess.Popen(args, env=env, stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE) as child:
        if personal:
            child.stdin.write(b"\0")
            child.stdin.flush()
            assert child.stdout.read(5)[:4] == b"OTS3"
        else:
            assert child.stdout.read(4) == b"OTS1"
        try:
            yield child
        finally:
            child.stdin.close()
            try:
                child.wait(timeout=5)
            except subprocess.TimeoutExpired:
                child.kill()
                raise


def send(child, keys):
    for key in keys:
        child.stdin.write((bytes(16) if "--panel" in child.args else b"") + bytes([key]))
        child.stdin.flush()
        size, = struct.unpack("<H", child.stdout.read(2))
        data = child.stdout.read(size)
        length, = struct.unpack_from("<H", data, 1)
        text = data[3:3 + length * 2].decode("utf-16-le")
    return text


def test(exe, profile, extra):
    assert exe.with_name("model.omp").is_dir(), "需要安装目录中的展开模型"
    env = dict(os.environ, LOCALAPPDATA=profile)
    state = studio(exe, env, "read")
    prefs = state["prefs"]
    prefs["phrases"] = [dict(id="test", code="nihao", text="初始短语",
                             enabled=True, weight=100, scheme_filter="all")]
    studio(exe, env, "save", prefs=prefs)
    with session(exe, env) as a, session(exe, env) as b:
        send(a, b"ni")
        prefs["phrases"][0]["text"] = "更新短语"
        studio(exe, env, "save", prefs=prefs)
        assert send(b, b"nihao ") == "更新短语"
        assert send(a, b"hao ") == "初始短语"
        assert send(a, b"nihao ") == "更新短语"
        if extra:
            other = studio(exe, env, "import", source=str(Path(extra).resolve()))
            assert len(other["models"]) == 2
            target = next(m["id"] for m in other["models"] if not m["active"])
            send(a, b"ni")
            for model in (target, state["active_model_id"]):
                changed = studio(exe, env, "switch", id=model)
                assert changed["active_model_id"] == model
                assert send(b, b"nihao ") == "更新短语"
            assert send(a, b"hao ") == "更新短语"


def test_clear(exe, profile):
    # 只在支持下列固定候选顺序的模型上启用。测试目录与日常学习库隔离。
    env = dict(os.environ, LOCALAPPDATA=profile)
    prefs = studio(exe, env, "read")["prefs"]
    prefs["learn_words"] = True
    studio(exe, env, "save", prefs=prefs)
    with session(exe, env, True) as a, session(exe, env, True) as b:
        assert send(a, b"gongshi ") == "公式"
        for _ in range(2):
            assert send(a, b"gongshi2") == "公示"
            a.stdin.write(bytes(16) + b"\xb0")
            send(a, b"\0")
        assert send(b, b"gongshi ") == "公示"
        send(a, b"gongshi")
        send(b, b"gongshi")
        studio(exe, env, "clear")
        assert send(a, b" ") == "公式"
        time.sleep(0.3)
        assert send(b, b" ") == "公式"
        assert studio(exe, env, "words") == []


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("exe", type=Path)
    parser.add_argument("extra", nargs="?")
    parser.add_argument("--learning", action="store_true")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as root:
        test(args.exe.resolve(), root, args.extra)
    if args.learning:
        with tempfile.TemporaryDirectory() as root:
            test_clear(args.exe.resolve(), root)
    print("OK")
