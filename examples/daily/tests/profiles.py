"""Check personal ownership, update review and recovery in installed profiles."""
import json
import shutil

from install import review
from terminal import screen

PERSONAL = """local plug = require("plug")
plug.setup({ { distribution = "orbmux/daily.orbmux" }, { import = "plugins" } })
plug.style({ dashboard = {
  keys = { b = "n", n = false },
  highlights = { Title = "fg=colour196,bold" },
} })
plug.reader("bundled")
plug.place({ kanban = "split" })
"""
DISABLED = 'return { { "orbmux/kanban.orbmux", name = "kanban", enabled = false } }\n'


def check_settings(t, config, bad_key=False):
    t.open("orbmux")
    t.shows("Daily")
    t.shows("Waiting ")
    assert "38;5;196" in t.run("capture-pane", "-pet", t.pane)
    t.keys("b")
    t.shows("New thread")
    t.keys("Escape")
    t.shows("Daily")
    t.command("help bindings")
    t.shows("plug.style")
    t.keys("Escape")
    t.shows("Daily")
    if bad_key:
        init = config / "init.lua"
        init.write_text(PERSONAL.replace('b = "n"', 'q = "n"'))
        t.command("Plug reload")
        t.shows("reserved")
        t.keys("q")
        t.shows("Daily")
        t.keys("b")
        t.shows("New thread")
        t.keys("Escape")
        init.write_text(PERSONAL)
        t.command("Plug reload")
        t.shows("Reloaded")
    t.command("Kanban")
    t.shows("Kanban  1")
    t.shows("Daily")
    t.keys("q")
    t.shows("Daily")
    t.close()


def existing(root, env, config, origins, release, width):
    git = release.local_sources(origins, env)
    init = config / "init.lua"
    init.write_text(PERSONAL)
    local = config / "lua/plugins"
    local.mkdir(parents=True)
    review(git, "install")
    lock = config / "plug-lock.json"
    baseline = json.loads(lock.read_text())
    remote = origins / "daily.orbmux"
    with screen(root, env, width) as t:
        check_settings(t, config, bad_key=True)
        changed = remote / "init.lua"
        changed.write_text(changed.read_text().replace("Waiting ", "Pending "))
        updated = release.commit(remote, "Update the default status line")
        assert updated in review(git, "update", accept=False)
        assert json.loads(lock.read_text()) == baseline
        review(git, "update")
        assert updated in lock.read_text()
        assert init.read_text() == PERSONAL
        t.open("orbmux")
        t.shows("Pending ")
        t.keys("b")
        t.shows("New thread")
        t.close()
        review(env, "rollback")
        assert json.loads(lock.read_text()) == baseline
        assert init.read_text() == PERSONAL
        check_settings(t, config)
        init.write_text(PERSONAL.split("plug.style")[0] + 'plug.dashboard("bundled")\n')
        (local / "board.lua").write_text(DISABLED)
        t.open("orbmux")
        assert "Daily" not in t.shows("n new thread")
        t.command("Kanban")
        t.shows("Unknown command :Kanban")
        t.command("Find")
        t.shows("Visible threads")
        t.close()
        t.open("orbmux", "--clean")
        assert "Daily" not in t.shows("n new thread")
        t.close()
        custom = config / "plugin"
        custom.mkdir(exist_ok=True)
        (custom / "mine.lua").write_text("""
orb.ui.dashboard("desk", function()
  return orb.buf.get_or_create("desk", { editable = false, text = "Personal landing" })
end)
orb.on("OrbAttached", function() return { layout = "desk" } end)
""")
        init.write_text(init.read_text() + """
plug.attach({ script = "mine.lua", layouts = {
  desk = { name = "home", plugin = "mine.lua", view = "desk" },
} })
""")
        t.open("orbmux")
        t.shows("Personal landing")
        t.close()
        t.open("orbmux", "--thread", "desk/main")
        assert "Personal landing" not in t.shows("i compose")
        t.close()
    return updated


def copied(root, env, config, origins, release):
    # The only repository available to this profile is the board itself.
    private = root / "only-board"
    private.mkdir()
    shutil.copytree(origins / "kanban.orbmux", private / "kanban.orbmux")
    folder = config / "lua/plugins"
    folder.mkdir(parents=True)
    shutil.copy(origins / "daily.orbmux/lua/plugins/kanban.lua", folder)
    review(release.local_sources(private, env), "install")
    lock = json.loads((config / "plug-lock.json").read_text())
    assert set(lock["plugins"]) == {"kanban"} and not lock.get("distributions")
    with screen(root, env, 50) as t:
        t.open("orbmux")
        t.shows("n new thread")
        t.command("Kanban")
        t.shows("Kanban  1")
        t.close()
