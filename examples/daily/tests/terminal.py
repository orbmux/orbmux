"""A standalone pseudo-terminal and disposable tmux servers for input and frame checks."""
import contextlib
import os
import pty
import select
import subprocess
import termios
import time


def wait_for(read, text, *, timeout=8):
    until = time.monotonic() + timeout
    while True:
        frame = read()
        if text in frame:
            return frame
        if time.monotonic() >= until:
            raise TimeoutError(f"Missing {text!r} in\n{frame}")
        time.sleep(0.03)


def standalone(env, width):
    """No tmux process or inherited terminal variables on the first launch."""
    master, slave = pty.openpty()
    termios.tcsetwinsize(slave, (32, width))
    output = bytearray()

    def read():
        while select.select([master], [], [], 0)[0]:
            output.extend(os.read(master, 16384))
        return output.decode(errors="replace")

    try:
        with subprocess.Popen(["orbmux"], cwd=env["HOME"], env=env, stdin=slave,
                              stdout=slave, stderr=slave) as child:
            try:
                wait_for(read, "Daily")
                os.write(master, b":Find\r")
                wait_for(read, "Visible threads")
                os.write(master, b"\x1b")
                output.clear()
                wait_for(read, "Daily")
                os.write(master, b"q")
                child.wait(timeout=5)
                assert child.returncode == 0
            finally:
                if child.poll() is None:
                    child.kill()
    finally:
        os.close(slave)
        os.close(master)


class Screen:
    def __init__(self, path, env, width):
        self.socket = path
        self.env = env
        self.run("-f", "/dev/null", "new-session", "-ds", "base", "-x", str(width),
                 "-y", "34", "/bin/sh")
        self.run("set", "-g", "default-shell", "/bin/sh")
        self.run("set", "-g", "default-size", f"{width}x34")
        self.run("set", "-s", "escape-time", "15")

    def run(self, *args):
        return subprocess.check_output(["tmux", "-S", self.socket, *args],
                                       cwd=self.env["HOME"], env=self.env, text=True).strip()

    def open(self, *args):
        self.pane = self.run("new-window", "-P", "-F", "#{pane_id}", "env",
                             "-u", "TMUX", "-u", "TMUX_PANE", "TERM=xterm-256color", *args)

    def close(self):
        self.run("kill-pane", "-t", self.pane)

    def keys(self, *keys):
        self.run("send-keys", "-t", self.pane, *keys)

    def command(self, name):
        self.keys(":" + name, "Enter")

    def frame(self):
        return self.run("capture-pane", "-pt", self.pane)

    def shows(self, text):
        return wait_for(self.frame, text)


@contextlib.contextmanager
def screen(root, env, width, name="tty"):
    term = Screen(root / (name + ".sock"), env, width)
    try:
        yield term
    finally:
        term.run("kill-server")
