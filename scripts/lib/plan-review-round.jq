# The one parse of a plan-review round file (scripts/verify-plan-review.sh
# runs this program exactly once per round). It selects the one supported
# schema whose schema/process constants equal the body's pair
# (workflows/plan-review/round.schema.json for plan-review-round/1,
# round.v2.schema.json for plan-review-round/2), validates the body against
# it, applies the per-round record-count
# limits, checks the cross-field rules a schema cannot express, and emits the
# flat records the shell reconstructs finding state and checks citations
# from, so no later stage has to parse the file again.
#
# Inputs:
#   $schemas -- --slurpfile: every supported round schema, in version order
#   $limits  -- --argjson: {findings, transitions, questions, evidence}
#
# Output: one record per line, fields joined by U+001F, each field escaped
# so that backslash, newline, tab, and CR become \\ \n \t \r (the shell
# decodes with printf %b). Record shapes:
#   meta <round> <previous_round_hash> <project_capture> <git_revision>
#        <plan.path> <plan.content_hash> <plan.review_content_hash>
#        <verdict> <reviewer.kind> <schema> <assessment> <reviewer.tier>
#        (assessment and reviewer.tier are empty for plan-review-round/1)
#   finding <id> <severity> <recommendation>
#   transition <finding> <state>
#   evidence <owner> <kind> <path> <line|section|artifact> <quote>
#   question <id>
# A validation failure halts with "refused: <diagnostic>" on stderr (exit 5).
#
# Schema subset: this validator understands type, required, properties,
# additionalProperties:false, enum, const, pattern, minimum, items, oneOf,
# and $ref into $defs. A titled node whose value is a scalar reports
# "<value> is not a <title>" in place of its low-level failures. Patterns are written in the
# JSON Schema (ECMA) dialect where ^ and $ anchor the whole string; they are
# translated to Oniguruma's \A and \z here because jq's ^ and $ are line
# anchors, and a multi-line string must not satisfy a single-line pattern.

# $root is the schema selected for the body; a $ref resolves only within it.
def resolve($root):
  if type == "object" and has("$ref")
  then $root["$defs"][(.["$ref"] | ltrimstr("#/$defs/"))]
  else . end;

def pair: [.properties.schema.const, .properties.process.const];

def anchored: sub("^\\^"; "\\A") | sub("\\$$"; "\\z");

def is_integer: type == "number" and . == floor;

def type_ok($types):
  (type) as $t
  | (($types | index([$t])) != null)
    or (is_integer and (($types | index(["integer"])) != null));

def errors($root; schema; path):
  . as $v
  | (schema | resolve($root)) as $s
  | [
      ( if ($s | has("type")) then
          ([$s.type] | flatten) as $types
          | if ($v | type_ok($types)) then empty
            else "\(path): expected \($types | join(" or ")), got \($v | type)" end
        else empty end ),
      ( if ($s | has("const")) then
          if $v == $s.const then empty
          else "\(path): \($v | tojson) is not \($s.const | tojson)" end
        else empty end ),
      ( if ($s | has("enum")) then
          if (($s.enum | index([$v])) != null) then empty
          else "\(path): \($v | tojson) is not one of \($s.enum | tojson)" end
        else empty end ),
      ( if ($s | has("pattern")) and ($v | type) == "string" then
          if ($v | test($s.pattern | anchored)) then empty
          else "\(path): \($v | tojson) does not match \($s.pattern)" end
        else empty end ),
      ( if ($s | has("minimum")) and ($v | type) == "number" then
          if $v >= $s.minimum then empty
          else "\(path): \($v) is below the minimum \($s.minimum)" end
        else empty end ),
      ( if ($v | type) == "object" then
          ( ($s.required // [])[] as $k
            | if ($v | has($k)) then empty
              else "\(path): missing required field \($k)" end ),
          ( ($v | keys_unsorted)[] as $k
            | if (($s.properties // {}) | has($k)) then
                ($v[$k] | errors($root; $s.properties[$k]; "\(path).\($k)"))
              elif ($s.additionalProperties == false) then
                "\(path): unexpected field \($k)"
              else empty end )
        else empty end ),
      ( if ($v | type) == "array" and ($s | has("items")) then
          ( ($v | to_entries)[] | .key as $i | .value | errors($root; $s.items; "\(path)[\($i)]") )
        else empty end ),
      ( if ($s | has("oneOf")) then
          ( [ $s.oneOf[] as $alt | ([$v | errors($root; $alt; path)] | length) ]
            | map(select(. == 0)) | length ) as $n
          | if $n == 1 then empty
            else
              # An object discriminated by a `kind` const reports the errors
              # of the alternative it names, instead of an opaque count.
              ( [ $s.oneOf[] | resolve($root)
                  | select(($v | type) == "object" and (.properties.kind.const? // null) != null
                           and .properties.kind.const == $v.kind) ] ) as $named
              | if ($named | length) == 1 then ($v | errors($root; $named[0]; path))
                else "\(path): \($v | tojson) matches \($n) of the \($s.oneOf | length) alternatives" end
            end
        else empty end )
    ]
  | if length > 0 and ($s | has("title")) and (($v | type) | . != "object" and . != "array")
    then ["\(path): \($v | tojson) is not a \($s.title)"]
    else . end
  | .[];

# Refusals are prefixed so the shell can tell them from jq's own parse
# errors without inspecting exit codes.
def refuse(msg): ("refused: " + msg + "\n") | halt_error(5);

def duplicates: group_by(.) | map(select(length > 1) | .[0]);

def field:
  if . == null then ""
  else tostring
    | gsub("\\\\"; "\\\\")
    | gsub("\n"; "\\n")
    | gsub("\t"; "\\t")
    | gsub("\r"; "\\r")
  end;

def record: map(field) | join("\u001f");

def evidence_records($owner):
  .[]
  | if .kind == "source" then ["evidence", $owner, "source", .path, .line, .quote]
    elif .kind == "doc" then ["evidence", $owner, "doc", .path, .section, .quote]
    else ["evidence", $owner, "command", .artifact, "", ""] end
  | record;

. as $v
| if ($v | type) != "object" then refuse("round body is not a JSON object") else . end
| ( [ $schemas[] | select(pair == [$v.schema, $v.process]) ] ) as $selected
| if ($selected | length) != 1 then
    refuse("unsupported schema/process contract: schema=\($v.schema | tojson) process=\($v.process | tojson); this verifier supports " + ([ $schemas[] | pair | "\(.[0]) under \(.[1])" ] | join(", ")))
  else . end
| $selected[0] as $root
# Record-count limits, read once and compared before anything else looks at
# the findings, so reconstruction never iterates an attacker-chosen number
# of records.
| if ($v.findings | type) == "array" and ($v.findings | length) > $limits.findings then
    refuse("limit findings-per-round (\($limits.findings)) exceeded: \($v.findings | length) findings")
  else . end
| if ($v.transitions | type) == "array" and ($v.transitions | length) > $limits.transitions then
    refuse("limit transitions-per-round (\($limits.transitions)) exceeded: \($v.transitions | length) transitions")
  else . end
| if ($v.questions | type) == "array" and ($v.questions | length) > $limits.questions then
    refuse("limit questions-per-round (\($limits.questions)) exceeded: \($v.questions | length) questions")
  else . end
| ( [ ($v.findings, $v.transitions | select(type == "array") | .[]
        | select(type == "object" and (.evidence | type) == "array" and (.evidence | length) > $limits.evidence)
        | (.id // .finding // "?")) ] ) as $over
| if ($over | length) > 0 then
    refuse("limit evidence-per-finding (\($limits.evidence)) exceeded by \($over[0] | tojson)")
  else . end
| ([ $v | errors($root; $root; "round") ]) as $errors
| if ($errors | length) > 0 then refuse($errors | join("\n")) else . end
| if ($v.round == 1) != ($v.previous_round_hash == null) then
    refuse("previous_round_hash must be null for round 1 and a sha256: hash for every later round (round \($v.round))")
  else . end
| if $v.reviewed_snapshot.project_capture == null and $v.reviewed_snapshot.git_revision == null then
    refuse("reviewed_snapshot names neither project_capture nor git_revision")
  else . end
| ($v.findings | map(.id) | duplicates) as $dup_findings
| if ($dup_findings | length) > 0 then
    refuse("finding id \($dup_findings[0]) appears more than once in round \($v.round)")
  else . end
| ($v.transitions | map(.finding) | duplicates) as $dup_transitions
| if ($dup_transitions | length) > 0 then
    refuse("finding \($dup_transitions[0]) is transitioned more than once in round \($v.round)")
  else . end
| ($v.questions | map(.id) | duplicates) as $dup_questions
| if ($dup_questions | length) > 0 then
    refuse("question id \($dup_questions[0]) appears more than once in round \($v.round)")
  else . end
| (
    ( ["meta", $v.round, $v.previous_round_hash, $v.reviewed_snapshot.project_capture,
       $v.reviewed_snapshot.git_revision, $v.plan.path, $v.plan.content_hash,
       $v.plan.review_content_hash, $v.verdict, $v.reviewer.kind,
       $v.schema, $v.assessment, $v.reviewer.tier] | record ),
    ( $v.transitions[] | .finding as $f | (["transition", $f, .state] | record), (.evidence | evidence_records("transition \($f)")) ),
    ( $v.findings[] | .id as $id | (["finding", $id, .severity, .recommendation] | record), (.evidence | evidence_records("finding \($id)")) ),
    ( $v.questions[] | ["question", .id] | record )
  )
