"""Compare the standard and fast mirroring transports under one fake-MCP case.

On the CLI side the fast transport differs only in routine taps on a calibrated
mirror: it adds ``"fgo_skip_report": true`` so that the server omits its
post-tap report. Every fail-closed check before an input is shared, so both
transports must request the same images, stop in the same place, and send the
same inputs apart from that flag.
"""
import json
from collections.abc import Callable

# Uncalibrated 1280x720 cases. Their taps (Pick, Start) never carry the flag.
PLAIN_CASES = {"scale", "moved", "changed-dialog", "recovered", "disconnected", "lost"}
# Calibrated 868x440 cases. Their first input is a routine scrollbar tap.
ROUTINE_TAP_CASES = {"mirrored-sent", "mirrored-moved", "mirrored-disconnected", "mirrored-changed"}

Observed = tuple[list[str], list[str], bool]


def compare_transports(exercise: Callable[..., Observed], binary: str, case: str) -> None:
    """Run ``case`` with each transport and require the same requests and inputs.

    Args:
        exercise: ``offline_mcp.exercise``. It runs the CLI in a new temporary
            directory and returns the MCP request names, the tap arguments as
            JSON lines and whether the CLI failed.
        binary: The ``fgo`` executable under test.
        case: A case name from ``PLAIN_CASES`` or ``ROUTINE_TAP_CASES``.

    Raises:
        AssertionError: If the case is unknown, a run does not stop, the
            requests differ, or the fast taps differ from the standard taps by
            anything other than ``fgo_skip_report`` on a routine tap.
    """
    assert case in PLAIN_CASES | ROUTINE_TAP_CASES, case
    stock_events, stock_taps, stock_failed = exercise(binary, case)
    fast_events, fast_taps, fast_failed = exercise(binary, case, fast=True)
    assert stock_failed and fast_failed, (case, stock_events, fast_events)
    assert stock_events == fast_events, (case, stock_events, fast_events)
    expected = [json.loads(tap) for tap in stock_taps]
    if case in ROUTINE_TAP_CASES:
        expected = [{**tap, "fgo_skip_report": True} for tap in expected]
    assert [json.loads(tap) for tap in fast_taps] == expected, (case, stock_taps, fast_taps)
    if case == "mirrored-sent":
        # The fast-only argument must actually reach the server once.
        assert len(expected) == 1, (case, fast_taps)
