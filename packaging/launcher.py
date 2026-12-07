"""Unified launcher entrypoint for standalone Rowforge release bundles."""

from __future__ import annotations

import sys


def main() -> int:
    """Launch Desktop GUI when double-clicked (no args), or CLI when subcommands are passed."""
    if len(sys.argv) <= 1:
        from rowforge.gui import launch_gui

        return launch_gui()

    from rowforge.cli import app

    app()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
