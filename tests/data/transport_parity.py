"""Compare the standard and fast mirroring transports under one fake-MCP case.

The fast transport only skips the server's post-tap report. Every fail-closed
check before an input belongs to the CLI, so both transports must request the
same images and send the same inputs, and both must stop.
"""
from collections.abc import Callable

# Cases from offline_mcp.py whose input is checked against a changed or lost mirror.
FAIL_CLOSED_CASES = {"scale", "moved", "changed-dialog", "recovered", "disconnected", "lost"}

Observed = tuple[list[str], list[str], bool]


def compare_transports(exercise: Callable[..., Observed], binary: str, case: str) -> None:
    """Run ``case`` with each transport and require identical requests and inputs.

    Args:
        exercise: ``offline_mcp.exercise``. It runs the CLI in a new temporary
            directory and returns the MCP request names, the tap arguments and
            whether the CLI failed.
        binary: The ``fgo`` executable under test.
        case: A fail-closed case name from ``FAIL_CLOSED_CASES``.

    Raises:
        AssertionError: If the case is unknown, a run does not stop, or the fast
            transport requests or sends anything the standard one does not.
    """
    assert case in FAIL_CLOSED_CASES, case
    stock = exercise(binary, case)
    fast = exercise(binary, case, fast=True)
    assert stock[2] and fast[2], (case, stock, fast)
    assert stock == fast, (case, stock, fast)
