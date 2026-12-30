# ORB-53 · Arrange windows

Start after ORB-52. Max effort **Yes** (`ultra`).

- [x] 1.1 Add layout tests for nested fixed and flexible dimensions, small rectangles, deterministic rounding and malformed specifications. Max effort **Yes** (`ultra`).
- [x] 2.1 Implement stable window targeting, configuration validation and commands. Verify focus and zoom after a sibling closes with pending work. Max effort **Yes** (`ultra`).
- [x] 3.1 Run `cargo test --locked --test plugin_placement --test plugin_buffers --test terminal_switch` with two unchanged plugins, a remapped prefix and narrow-to-wide recovery. Max effort **Yes** (`ultra`).
- [x] 4.1 Publish a nested layout in the guide. Check that the ordinary popup and split examples still open as documented. Max effort **No** (`default`).
- [x] 5.1 Run `cargo test --locked` and `openspec validate compose-window-layouts --strict`. Archive this change after its checks pass, update the roadmap links and validate all specs. Max effort **No** (`default`).
