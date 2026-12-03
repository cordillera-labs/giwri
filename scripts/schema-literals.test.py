#!/usr/bin/env python3
"""Witness scripts/schema-literals.py: convert and check.

`convert` must preserve every literal's value exactly and be idempotent;
`check` must flag a hard-coded current-version document literal, pass a
converted tree, honour the keep list, and pass a root with no version source.
The script is loaded by path because `python3 -I` cannot import a hyphenated
module name.
"""

import importlib.util
import pathlib
import subprocess
import sys
import tempfile
import unittest

SCRIPT = pathlib.Path(__file__).resolve().parent / "schema-literals.py"
REPO = SCRIPT.parent.parent
_spec = importlib.util.spec_from_file_location("schema_literals", SCRIPT)
sl = importlib.util.module_from_spec(_spec)
sys.modules[_spec.name] = sl
_spec.loader.exec_module(sl)

V = "0.6.0"
P = "giwri_grammar::"
TEST_FILE = "crates/giwri-cli/src/thing.rs"
NO_KEEP = sl.Keep([])


def convert(text, path=TEST_FILE, keep=NO_KEEP):
    return sl.convert_source(path, text, V, keep)


class Convert(unittest.TestCase):
    def assertConverts(self, before, after, path=TEST_FILE):
        result = convert(before, path)
        self.assertEqual(result.refusals, [], result.refusals)
        self.assertEqual(result.text, after)
        again = convert(result.text, path)
        self.assertEqual(again.text, result.text, "convert is not idempotent")
        self.assertEqual(again.converted, 0)

    def assertRefuses(self, before, path=TEST_FILE):
        result = convert(before, path)
        self.assertEqual(result.text, before)
        self.assertEqual(len(result.refusals), 1, result.refusals)

    # Rule 3: a literal that starts with the schema line.
    def test_a_leading_plain_line(self):
        self.assertConverts(
            'let t = "giwri_schema = \\"0.6.0\\"\\n[ritual]\\n";',
            f'let t = concat!({P}schema_line!(), "[ritual]\\n");')

    def test_an_exact_line(self):
        self.assertConverts(
            'const L: &str = "giwri_schema = \\"0.6.0\\"\\n";',
            f'const L: &str = {P}schema_line!();')

    def test_a_raw_literal_with_a_leading_newline(self):
        self.assertConverts(
            'const R: &str = r#"\ngiwri_schema = "0.6.0"\n[ritual]\n"#;',
            f'const R: &str = concat!("\\n", {P}schema_line!(), r#"[ritual]\n"#);')

    def test_a_leading_raw_line_keeps_its_hashes(self):
        self.assertConverts(
            'f(r##"giwri_schema = "0.6.0"\nname = "x"#"##);',
            f'f(concat!({P}schema_line!(), r##"name = "x"#"##));')

    def test_a_continuation_after_the_line(self):
        self.assertConverts(
            'let t = "giwri_schema = \\"0.6.0\\"\\n\\\n    [ritual]\\n";',
            f'let t = concat!({P}schema_line!(), "\\\n    [ritual]\\n");')

    # Rule 2: inside concat!, splice rather than nest.
    def test_a_line_alone_inside_concat(self):
        self.assertConverts(
            'concat!("giwri_schema = \\"0.6.0\\"\\n", "[ritual]\\n")',
            f'concat!({P}schema_line!(), "[ritual]\\n")')

    def test_a_leading_line_inside_concat_splices_its_rest(self):
        self.assertConverts(
            'concat!("giwri_schema = \\"0.6.0\\"\\n[ritual]\\n", "x")',
            f'concat!({P}schema_line!(), "[ritual]\\n", "x")')

    def test_concat_as_a_format_string(self):
        self.assertConverts(
            'format!(concat!("giwri_schema = \\"0.6.0\\"\\n", "{}"), x)',
            f'format!(concat!({P}schema_line!(), "{{}}"), x)')

    # Rule 4: the version elsewhere in the literal.
    def test_a_mid_literal_version_is_split(self):
        self.assertConverts(
            'let t = "x = 1\\ngiwri_schema = \\"0.6.0\\"\\n";',
            f'let t = concat!("x = 1\\ngiwri_schema = \\"", {P}schema_version!(), "\\"\\n");')

    # Rule 1: a format string takes a named argument, even when it starts
    # with the schema line and captures implicitly.
    def test_a_format_string_with_an_implicit_capture(self):
        self.assertConverts(
            'format!("giwri_schema = \\"0.6.0\\"\\n{body}")',
            'format!("giwri_schema = \\"{giwri_schema_version}\\"\\n{body}", '
            f'giwri_schema_version = {P}SCHEMA_VERSION)')

    def test_a_format_string_with_a_trailing_comma_and_nested_arguments(self):
        self.assertConverts(
            'format!(\n    "giwri_schema = \\"0.6.0\\"\\n{}",\n    f(a, b),\n)',
            'format!(\n    "giwri_schema = \\"{giwri_schema_version}\\"\\n{}",\n    f(a, b),'
            f' giwri_schema_version = {P}SCHEMA_VERSION,\n)')

    def test_write_takes_its_format_string_second(self):
        self.assertConverts(
            'write!(out, "giwri_schema = \\"0.6.0\\"\\n")',
            'write!(out, "giwri_schema = \\"{giwri_schema_version}\\"\\n", '
            f'giwri_schema_version = {P}SCHEMA_VERSION)')

    def test_an_assert_eq_operand_is_an_expression(self):
        self.assertConverts(
            'assert_eq!(text, "giwri_schema = \\"0.6.0\\"\\n");',
            f'assert_eq!(text, {P}schema_line!());')

    def test_the_matches_expression_slot(self):
        self.assertConverts(
            'matches!(parse("giwri_schema = \\"0.6.0\\"\\n"), Ok(_))',
            f'matches!(parse({P}schema_line!()), Ok(_))')

    # Where the literal sits in the grammar crate.
    def test_grammar_test_code_is_converted(self):
        self.assertConverts(
            'fn f() { "giwri_schema = \\"0.6.0\\"\\n"; }',
            f'fn f() {{ {P}schema_line!(); }}',
            path="crates/giwri-grammar/src/ritual/tests.rs")
        self.assertConverts(
            'fn p() {}\n#[cfg(test)]\nmod tests { const T: &str = "giwri_schema = \\"0.6.0\\"\\n"; }',
            f'fn p() {{}}\n#[cfg(test)]\nmod tests {{ const T: &str = {P}schema_line!(); }}',
            path="crates/giwri-grammar/src/document.rs")

    def test_grammar_production_code_is_refused(self):
        self.assertRefuses('const T: &str = "giwri_schema = \\"0.6.0\\"\\n";',
                           path="crates/giwri-grammar/src/document.rs")

    # Refusals.
    def test_refusals(self):
        for text in [
            'let b = b"giwri_schema = \\"0.6.0\\"\\n";',
            'format!("giwri_schema = \\"0.6.0\\"\\n{0}", x)',
            'include_str!("giwri_schema = \\"0.6.0\\"\\n")',
            'match t { "giwri_schema = \\"0.6.0\\"\\n" => 1, _ => 0 }',
            '#[doc = "giwri_schema = \\"0.6.0\\""]\nfn f() {}',
            'mystery!("giwri_schema = \\"0.6.0\\"\\n")',
            'matches!(t, "giwri_schema = \\"0.6.0\\"\\n")',
        ]:
            with self.subTest(text=text):
                self.assertRefuses(text)

    def test_other_versions_comments_and_bare_versions_are_left_alone(self):
        for text in [
            'let t = "giwri_schema = \\"0.5.1\\"\\n";',
            '// "giwri_schema = \\"0.6.0\\"\\n"\n/* "giwri_schema = \\"0.6.0\\"" */',
            'assert_eq!(v, "0.6.0");',
        ]:
            with self.subTest(text=text):
                result = convert(text)
                self.assertEqual((result.text, result.converted, result.refusals),
                                 (text, 0, []))

    def test_the_lexer_survives_char_literals_lifetimes_and_raw_quotes(self):
        self.assertConverts(
            "fn f<'a>(q: char) -> bool { q == '\"' && g(r##\"a \"# b\"##, \"giwri_schema = \\\"0.6.0\\\"\\n\") }",
            "fn f<'a>(q: char) -> bool { q == '\"' && g(r##\"a \"# b\"##, " + P + "schema_line!()) }")

    def test_the_value_check_rejects_a_wrong_rewrite(self):
        old = '"giwri_schema = \\"0.6.0\\"\\n[ritual]\\n"'
        right = [sl.Macro("schema_line"), sl.Piece("plain", 0, "[ritual]\\n")]
        sl.verify_rewrite(old, right, V)
        wrong = [sl.Macro("schema_line"), sl.Piece("plain", 0, "[ritul]\\n")]
        with self.assertRaises(sl.ValueMismatch):
            sl.verify_rewrite(old, wrong, V)

    def test_the_keep_list_by_path_and_by_item(self):
        text = ('const KEPT: &str = "giwri_schema = \\"0.6.0\\"\\n";\n'
                'fn kept_fn() { let t = "giwri_schema = \\"0.6.0\\"\\n"; }\n'
                'fn other() { let t = "giwri_schema = \\"0.6.0\\"\\n"; }\n')
        keep = sl.Keep.parse(f"{TEST_FILE}::KEPT  # doc copy\n{TEST_FILE}::kept_fn  # golden\n")
        result = convert(text, keep=keep)
        self.assertEqual(result.converted, 1)
        self.assertIn(f"fn other() {{ let t = {P}schema_line!(); }}", result.text)
        self.assertEqual(convert(text, keep=sl.Keep.parse(f"{TEST_FILE}  # all\n")).converted, 0)
        self.assertEqual(convert(text, keep=sl.Keep.parse("crates/giwri-cli/  # dir\n")).converted, 0)


DOCUMENTS = 'macro_rules! schema_version {\n    () => {\n        "0.6.0"\n    };\n}\n'


class Check(unittest.TestCase):
    def tree(self, files):
        root = pathlib.Path(tempfile.mkdtemp())
        self.addCleanup(subprocess.run, ["rm", "-rf", str(root)])
        for name, text in files.items():
            path = root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text)
        subprocess.run(["git", "init", "-q", str(root)], check=True)
        subprocess.run(["git", "-C", str(root), "add", "-A"], check=True)
        return root

    def test_a_new_literal_is_flagged_and_a_converted_tree_passes(self):
        literal = 'const T: &str = "giwri_schema = \\"0.6.0\\"\\n";\n'
        root = self.tree({sl.VERSION_SOURCE: DOCUMENTS, TEST_FILE: literal})
        version, violations = sl.check(root, NO_KEEP)
        self.assertEqual(version, V)
        self.assertEqual(len(violations), 1)
        self.assertIn(f"{TEST_FILE}:1:", violations[0])
        (root / TEST_FILE).write_text(convert(literal).text)
        self.assertEqual(sl.check(root, NO_KEEP), (V, []))

    def test_the_keep_list_applies_to_check(self):
        literal = 'const T: &str = "giwri_schema = \\"0.6.0\\"\\n";\n'
        root = self.tree({sl.VERSION_SOURCE: DOCUMENTS, TEST_FILE: literal})
        self.assertEqual(sl.check(root, sl.Keep.parse(f"{TEST_FILE}::T  # golden\n")), (V, []))

    def test_a_root_without_the_macro_passes(self):
        root = self.tree({"crates/giwri-grammar/src/vocabulary/documents.rs":
                          'pub const SCHEMA_VERSION: &str = "0.6.0";\n',
                          TEST_FILE: 'const T: &str = "giwri_schema = \\"0.6.0\\"\\n";\n'})
        self.assertEqual(sl.check(root, NO_KEEP), (None, []))

    def test_the_cli_exit_codes(self):
        literal = 'const T: &str = "giwri_schema = \\"0.6.0\\"\\n";\n'
        root = self.tree({sl.VERSION_SOURCE: DOCUMENTS, TEST_FILE: literal})
        run = lambda: subprocess.run([sys.executable, "-I", str(SCRIPT), "check", "--root", str(root)],
                                     capture_output=True, text=True)
        self.assertEqual(run().returncode, 1)
        (root / TEST_FILE).write_text(convert(literal).text)
        self.assertEqual(run().returncode, 0)

    def test_the_real_repository_has_a_version_source(self):
        self.assertIsNotNone(sl.read_version(REPO),
                             "check found no schema_version! macro, so it would check nothing")


if __name__ == "__main__":
    result = unittest.main(exit=False, verbosity=1).result
    if not result.wasSuccessful():
        sys.exit(1)
    print("schema-literals tests passed")
