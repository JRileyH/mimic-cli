"""The mimic command line: everything it does is a request to a mimic server over HTTP (the
server repo's docs/api.md). Nothing here renders or checks anything itself.

    cli.py      the commands
    bundle.py   your own files, sent along with a request
    steps.py    a flow's questions (create, level-up, edit) at the terminal
    http.py     requests, and the server's problems as errors
    config.py   which server, and its key
    files.py    saving what the server made where --out says
    common.py   inputs as typed (<ref>[:count][=name]), slugs, paths as messages show them
"""

# The name of the console command. The real entry point is declared in pyproject.toml under
# [project.scripts]; keep the two in sync if you rename it. Only used in help text and hints.
COMMAND_NAME = "mimic"
