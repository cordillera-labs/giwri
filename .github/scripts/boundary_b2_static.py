from pathlib import Path
import subprocess


def replace_once(path: str, old: str, new: str) -> None:
    p = Path(path)
    text = p.read_text()
    if new in text:
        return
    if old not in text:
        raise RuntimeError(f"missing anchor in {path}: {old[:120]!r}")
    p.write_text(text.replace(old, new, 1))


replace_once(
    "crates/giwri-exec/src/input_conflict.rs",
    "            (Disposition::Skipped, false),\n        ] {",
    "            (Disposition::Skipped, false),\n            (Disposition::PublishAmbiguous, false),\n        ] {",
)
replace_once(
    "crates/giwri-exec/src/input_conflict.rs",
    "        assert_eq!(Disposition::ALL.len(), 6);",
    "        assert_eq!(Disposition::ALL.len(), 7);",
)
replace_once(
    "crates/giwri-exec/src/view_assembly.rs",
    "            \"/app/publish\",\n",
    "",
)
replace_once(
    "crates/giwri-exec/src/view_assembly.rs",
    "        assert!(view.path().join(\"app/publish\").is_dir());\n",
    "",
)

subprocess.run(["cargo", "+stable", "fmt", "--all"], check=True)
subprocess.run(["cargo", "+stable", "test", "-p", "giwri-exec", "--lib"], check=True)
