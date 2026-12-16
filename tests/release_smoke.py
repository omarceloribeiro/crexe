"""Run a packaged engine with .NET, simulated Ollama and an isolated home."""
import argparse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import threading

SOURCE = """using System;
class Program {
    static int Main(string[] args) {
        if (args.Length > 0 && args[0] == "--crexe-self-test") return 0;
        Console.WriteLine("CREXE-42");
        return 0;
    }
}
"""
WINUI = """namespace CrexeApp;
public class MainWindow : Microsoft.UI.Xaml.Window { public MainWindow() { Title="CREXE"; } }
public static class SelfTest { public static bool Run() => true; }
"""


def check_winui_window(executable, env):
    # Inspect and close only the process created by this fixture.
    from windows_ux import USER, main_window, until

    process = subprocess.Popen([executable], env=env, cwd=executable.parent)
    try:
        def window():
            if process.poll() is not None:
                raise AssertionError(f"WinUI exited before opening a window ({process.returncode})")
            return main_window(process.pid)

        hwnd = until(window)
        USER.PostMessageW(hwnd, 0x0010, 0, 0)  # WM_CLOSE
        assert process.wait(timeout=20) == 0
        print("WinUI 3: standalone window opened and closed")
    finally:
        if process.poll() is None:
            process.kill()
            process.wait()


def smoke(engine, profile, check_window=False):
    requests = []

    class Fixture(BaseHTTPRequestHandler):
        def do_POST(self):
            requests.append(json.loads(self.rfile.read(int(self.headers["Content-Length"])))["messages"])
            source = WINUI if profile == "dotnet-winui3" else SOURCE
            output = {"profile": profile, "reason": "Requested C# stack", "files": [
                {"path": "Program.cs", "content": "invalid code" if len(requests) == 1 else source}
            ]}
            body = json.dumps({"message": {"content": json.dumps(output)}, "done": True, "done_reason": "stop"}).encode()
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

    with tempfile.TemporaryDirectory() as work, ThreadingHTTPServer(("127.0.0.1", 0), Fixture) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        root = Path(work).resolve()
        home = root / "engine"
        env = dict(os.environ, CREXE_HOME=str(home), DOTNET_CLI_TELEMETRY_OPTOUT="1")

        def run(*cmd, ok=True):
            result = subprocess.run(cmd, env=env, cwd=root, capture_output=True, timeout=360)
            if (result.returncode == 0) != ok:
                raise AssertionError((cmd, result.stdout[-2000:], result.stderr[-1000:]))
            return result.stdout.decode("utf-8", errors="replace")

        run(engine, "install")
        installed = home / "releases/v1" / engine.name
        config = home / "config.toml"
        config.write_text(f"""version=1
default_provider="mock"
preferred_profile="{profile}"
[execution]
allowed_tools=["dotnet","winapp"]
[providers.mock]
kind="ollama"
model="fixture"
base_url="http://127.0.0.1:{server.server_port}"
[prompts]
generate='Gerar ✨ {{{{request}}}}'
edit='Editar {{{{previous}}}} {{{{sources}}}} {{{{request}}}}'
repair='Corrigir {{{{previous}}}} {{{{request}}}} {{{{sources}}}} {{{{diagnostics}}}} {{{{contract}}}}'
""", encoding="utf-8")
        recipe = root / "Ação 42.crexe"
        recipe.write_text("Mostrar 42", encoding="utf-8")
        run(installed, recipe, "--no-run")
        assert requests[0][1]["content"] == "Gerar ✨ Mostrar 42"
        assert f"Prefer profile {profile}" in requests[0][0]["content"]
        assert requests[1][1]["content"].startswith("Corrigir ")
        pointer, = (home / "cache/.documents").glob("name-*.json")

        def current():
            return home / "cache" / json.loads(pointer.read_bytes())["revision"]

        first = current()
        copy = root / "outra pasta" / recipe.name
        copy.parent.mkdir()
        shutil.copyfile(recipe, copy)
        assert "Cache hit" in run(installed, copy, "--no-run")
        assert first == current() and len(requests) == 2
        copy.write_text("Mostrar 84", encoding="utf-8")
        run(installed, copy, "--no-run", ok=False)
        assert first == current() and len(requests) == 2
        config.write_text(config.read_text(encoding="utf-8").replace(f'preferred_profile="{profile}"', 'preferred_profile="none"'), encoding="utf-8")
        run(installed, copy, "--rebuild", "--no-run")
        assert len(requests) == 3 and requests[2][1]["content"].startswith("Editar ")
        assert "Choose freely" in requests[2][0]["content"] and "Prefer profile" not in requests[2][0]["content"]
        assert current() != first and first.is_dir()
        assert "Cache hit" in run(installed, copy, "--no-run")
        assert len(requests) == 3
        server.shutdown()
        build = root / "shared"
        shutil.copytree(current() / "build", build)
        for suffix in [".dll", ".runtimeconfig.json", ".deps.json"]:
            assert (build / (recipe.stem + suffix)).is_file()
        executable = build / (recipe.stem + (".exe" if os.name == "nt" else ""))
        run(executable, "--crexe-self-test")
        if check_window:
            check_winui_window(executable, env)
        if profile == "dotnet-console":
            assert "CREXE-42" in run(executable)
            assert "CREXE-42" in run(installed, copy)
            bundle = root / "accepted.crexb"
            run(installed, "bundle", "create", copy, "--output", bundle)
            run(installed, "bundle", "verify", bundle)
            assert "CREXE-42" in run(installed, "bundle", "run", bundle)
        print(f"{profile}: installation, prompts, repair, preference, copy, conflict, edit, cache, standalone output OK")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("engine", type=Path)
    parser.add_argument("--profile", choices=["dotnet-console", "dotnet-winui3"], default="dotnet-console")
    parser.add_argument("--check-window", action="store_true", help="Check a visible WinUI 3 window on Windows")
    args = parser.parse_args()
    if args.check_window and (os.name != "nt" or args.profile != "dotnet-winui3"):
        parser.error("--check-window requires Windows and --profile dotnet-winui3")
    smoke(args.engine.resolve(), args.profile, args.check_window)
