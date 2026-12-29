"""Independent navigation expectations preserved from Tools/TestNavigation.py.

These 20 bindings are specified by hand. Exercise each on both space keys in
both navigation modes without consulting the product action catalogue.
"""
from dataclasses import dataclass
from datetime import date, timedelta


PATTERNS = {
    "-": [("-", 1, "PageUp"), ("=", 2, "PageDown"), ("I", 4, "Up"), ("J", 5, "Left"),
          ("K", 6, "Down"), ("L", 7, "Right"), ("H", 8, "Home"), ("N", 9, "End")],
    "D": [("I", 10, "Ctrl+Up"), ("J", 11, "Ctrl+Left"), ("K", 12, "Ctrl+Down"),
          ("L", 13, "Ctrl+Right")],
    "S": [("I", 16, "Shift+Up"), ("J", 17, "Shift+Left"),
          ("K", 18, "Shift+Down"), ("L", 19, "Shift+Right")],
    "A": [("H", 14, "Ctrl+Home"), ("N", 15, "Ctrl+End"),
          ("J", 20, "Ctrl+Shift+Left"), ("L", 21, "Ctrl+Shift+Right")],
}


@dataclass(frozen=True)
class Case:
    day: str
    side: str
    mode: str
    prefix: str
    key: str
    action: int
    chord: str

    @property
    def keys(self):
        keys = ["Space" if self.side == "L" else "F13"]
        if self.prefix != "-":
            keys.append(self.prefix)
        return [*keys, self.key]

    @property
    def label(self):
        return f"{self.mode} {'+'.join(self.keys)} ({self.day})"


def cases():
    result = []
    for side in ("L", "R"):
        for mode in ("char", "word"):
            for prefix, entries in PATTERNS.items():
                for key, action, chord in entries:
                    if mode == "word" and prefix in ("-", "D") and key in ("J", "L"):
                        other = "D" if prefix == "-" else "-"
                        _, action, chord = next(item for item in PATTERNS[other] if item[0] == key)
                    day = date(2025, 1, 1) + timedelta(days=len(result))
                    result.append(Case(day.isoformat(), side, mode, prefix, key, action, chord))
    return result
