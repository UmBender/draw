#!/usr/bin/env bash
# Unattended runner for a planned batch of tasks (skill batch-tasks).
#
# Runs one non-interactive agent session per workflow step (Claude Code, or
# Google's Antigravity CLI `agy`), strictly one at a time, in the order of
# .batch/queue. Survives what usually kills a night run: usage limits
# (waits for the reset, then a fresh session continues), network loss
# (waits for the network), crashes and reboots (run again: the interrupted
# task continues from git).
#
# Every Claude Code session runs in sandbox.sh (bwrap: the repository
# writable, the rest read-only, no credentials) with every command allowed
# except a short deny list (.batch/settings.json), and the runner guards
# the git refs around it (ADR-T81-1). A task blocks only for the owner
# (`blocked-owner`) or the machine (`blocked-env`) (ADR-T81-2).
#
# Usage: batch.sh check|run|stop [--after-task|--after-step|--clear]|status|report|cost|reset <ID>|unblock <ID>
#
# Environment (all optional):
#   BATCH_TASK_TIMEOUT   seconds per session attempt        (default 14400)
#   BATCH_MAX_ATTEMPTS   failed attempts before giving up   (default 2)
#   BATCH_AGENT          default agent: claude or agy       (default claude)
#   BATCH_MODEL          default model of a session         (default sonnet
#                        for claude, gemini-4-hydrogen-high for agy)
#   BATCH_EFFORT         default effort level of a session  (default medium;
#                        agy gets --effort only from a queue line)
#                        A queue line can override all three for its task:
#                        `T18 after:T22 agent=agy model=gemini-4-argon-high`.
#                        `impl=<model>[/<effort>]` splits a task in two
#                        phases: steps 1–4 (spec, failing tests, models) on
#                        model=/effort=, then steps 5–7 on the impl model,
#                        e.g. `T32 main model=opus effort=high impl=haiku`.
#                        agy runs outside the sandbox; its PreToolUse hook
#                        (agy-gate.py, in .agents/hooks.json) applies the
#                        same deny list and runs each command in sandbox.sh.
#   BATCH_STEP_MODE      session granularity: phase or step  (default phase)
#                        `phase`: steps 1–4 in one session, steps 5–7 in the
#                        next (still one atomic commit per workflow step).
#                        `step`: one workflow step per session.
#   BATCH_SESSION_BUDGET USD a single session may spend before it is
#                        stopped (--max-budget-usd)         (default 1.50)
#                        Every session starts with an empty context; a session
#                        that reaches the budget is replaced by a fresh one
#                        that continues from git. Sessions are never resumed
#                        (--resume).
#   BATCH_MAX_SESSIONS   sessions per phase of a task before it
#                        blocks                             (default 30)
#   BATCH_LIMIT_WAIT     seconds between checks while a usage limit
#                        lasts (no cap: waits until it is restored)
#                                                           (default 900)
#   BATCH_NET_WAIT       seconds between network checks     (default 120)
#   BATCH_STOP_AT        epoch seconds: start nothing new after this
#   BATCH_MIN_FREE_GB    free disk space required           (default 5)
#   BATCH_MEMORY_MAX     hard memory cap of the whole batch, agents and
#                        commands, without swap (ADR-T204-1) (default none)
#   BATCH_MEMORY_HIGH    with BATCH_MEMORY_MAX: memory where the kernel
#                        starts to throttle the batch        (default none)
#   BATCH_NOTIFY         desktop notifications: on or off   (default on)
#   BATCH_NOTIFY_BIN     notification command               (default notify-send)
#   CLAUDE_BIN           claude executable                  (default claude)
#   AGY_BIN              agy executable                     (default agy)
#   BWRAP_BIN            bwrap executable                   (default bwrap)
#   BATCH_VERIFY         gates re-run (in the sandbox) on a branch in
#                        review (default: scripts/check.sh)
#   BATCH_VERIFY_FULL    gates re-run for queue lines with `verify=full`
#                        (default: check.sh, e2e.sh and coverage.sh)
#   Spec gate of a split task (ADR-T81-2, ADR-0003), run in the sandbox on
#   spec-done:
#   BATCH_SPEC_TYPECHECK must pass                (default cargo check --all-targets;
#                        empty: skipped)
#   BATCH_SPEC_TESTS     writes a JUnit report to {junit} (default: none;
#                        --changed {base} --reporter=junit; empty: skipped).
#                        Tests in files the spec did not change must pass; none
#                        may fail by
#   BATCH_SPEC_BAD_FAILURES (regex: document is not defined, missing module,
#                        syntax error, is not a function, …)
#   BATCH_SPEC_RETRIES   new spec sessions after a failed gate (default 2)
#   Audit of test changes after the spec (impl and repair phases):
#   BATCH_TEST_FILES     regex of test file paths
#   BATCH_TEST_COUNT     regex whose count may not fall  (expect( it( test()
#   BATCH_TEST_SKIP      regex no added line may match   (.skip .only .todo …)
#   BATCH_TEST_FROZEN    path prefix never changed       (tests/regressions/)
#   BATCH_TEST_EXPECT    regex of lines listed for review when changed
#   BATCH_REPAIR_RETRIES `repair` rounds before blocked-owner (default 2)
#   Independent evaluation of a task whose gates are green (ADR-T207-1):
#   BATCH_EVAL           on or off                          (default on;
#                        `eval=off` on a queue line for one task)
#   BATCH_EVAL_MODEL     model of the evaluator             (default opus)
#   BATCH_EVAL_EFFORT    its effort                         (default medium)
#   BATCH_EVAL_BUDGET    USD one evaluation may spend       (default 3.00)
#   BATCH_EVAL_ROUNDS    times it may send a task back; after that the task
#                        ends in review, marked as contested (default 2)
set -uo pipefail

ROOT=$(git rev-parse --show-toplevel) || exit 2
cd "$ROOT" || exit 2
SKILL_DIR=$(cd "$(dirname "$0")" && pwd)
B="$ROOT/.batch"
SANDBOX="$SKILL_DIR/sandbox.sh"
JUNIT_CHECK="$SKILL_DIR/junit-check.py"
CLAUDE_BIN=${CLAUDE_BIN:-claude}
AGY_BIN=${AGY_BIN:-agy}
AGENT=${BATCH_AGENT:-claude}
TASK_TIMEOUT=${BATCH_TASK_TIMEOUT:-14400}
MAX_ATTEMPTS=${BATCH_MAX_ATTEMPTS:-2}
SESSION_BUDGET=${BATCH_SESSION_BUDGET:-1.50}
STEP_MODE=${BATCH_STEP_MODE:-phase}
MAX_SESSIONS=${BATCH_MAX_SESSIONS:-30}
MODEL=${BATCH_MODEL:-}
EFFORT=${BATCH_EFFORT:-medium}
LIMIT_WAIT=${BATCH_LIMIT_WAIT:-900}
NET_WAIT=${BATCH_NET_WAIT:-120}
NOTIFY=${BATCH_NOTIFY:-on}
NOTIFY_BIN=${BATCH_NOTIFY_BIN:-notify-send}
STOP_AT=${BATCH_STOP_AT:-}
MIN_FREE_GB=${BATCH_MIN_FREE_GB:-5}
if [[ $AGENT == agy ]]; then NET_URL=${BATCH_NET_URL:-https://www.googleapis.com}; else NET_URL=${BATCH_NET_URL:-https://api.anthropic.com}; fi
VERIFY=${BATCH_VERIFY:-scripts/check.sh}
VERIFY_FULL=${BATCH_VERIFY_FULL:-scripts/check.sh && scripts/e2e.sh && bash scripts/coverage.sh}
# `-` (not `:-`): an empty value switches that part of the gate off.
DEFAULT_SPEC_TESTS=''
SPEC_TYPECHECK=${BATCH_SPEC_TYPECHECK-cargo check --workspace --all-targets}
SPEC_TESTS=${BATCH_SPEC_TESTS-$DEFAULT_SPEC_TESTS}
SPEC_BAD=${BATCH_SPEC_BAD_FAILURES-'(document|window|navigator|localStorage) is not defined|ReferenceError|Cannot find (module|package)|Failed to (resolve|load)|ERR_MODULE_NOT_FOUND|SyntaxError|is not a function|is not a constructor|Transform failed|ModuleNotFoundError|ImportError|NameError|collection failure'}
SPEC_RETRIES=${BATCH_SPEC_RETRIES:-2}
TEST_FILES=${BATCH_TEST_FILES-'\.rs$|(^|/)tests/'}
TEST_COUNT=${BATCH_TEST_COUNT-'#\[test\]|\bassert(_eq|_ne|_matches)?!|\bprop_assert\w*!'}
TEST_SKIP=${BATCH_TEST_SKIP-'#\[ignore'}
TEST_FROZEN=${BATCH_TEST_FROZEN-tests/snapshots/regressions/}
TEST_EXPECT=${BATCH_TEST_EXPECT-'assert'}
REPAIR_RETRIES=${BATCH_REPAIR_RETRIES:-2}
EVAL=${BATCH_EVAL:-on}
EVAL_MODEL=${BATCH_EVAL_MODEL:-opus}
EVAL_EFFORT=${BATCH_EVAL_EFFORT:-medium}
EVAL_BUDGET=${BATCH_EVAL_BUDGET:-3.00}
EVAL_ROUNDS=${BATCH_EVAL_ROUNDS:-2}

log() {
    mkdir -p "$B"
    printf '%s %s\n' "$(date -Is)" "$*" | tee -a "$B/runner.log" >&2
}

event() { # event TASK KIND RESULT [SECONDS] [DETAIL]: one line of .batch/events.jsonl
    command -v jq >/dev/null || return 0
    jq -cn --arg ts "$(date -Is)" --arg task "$1" --arg kind "$2" --arg result "$3" \
        --arg seconds "${4:-}" --arg detail "${5:-}" \
        --arg sha "$(git rev-parse -q --verify "$(task_branch "$1")" 2>/dev/null)" \
        '{ts: $ts, task: $task, kind: $kind, result: $result, sha: $sha}
         + (if $seconds == "" then {} else {seconds: ($seconds | tonumber)} end)
         + (if $detail == "" then {} else {detail: $detail} end)' >>"$B/events.jsonl" 2>/dev/null || true
}

notify() { # notify URGENCY TITLE [BODY]: desktop notification via notify-send (best-effort)
    [[ ${NOTIFY:-on} == off ]] && return 0
    command -v "$NOTIFY_BIN" >/dev/null 2>&1 || return 0
    "$NOTIFY_BIN" --app-name=draw-batch --urgency="$1" -- "$2" "${3:-}" >/dev/null 2>&1 || true
}

die() {
    log "ERROR: $*"
    [[ -n ${BATCH_RUNNING_CMD:-} ]] && notify critical "Batch parou" "$*"
    exit 1
}

# The runner's own writes to git never run a hook or fsmonitor that a
# session might have left (sessions cannot write .git/config or .git/hooks).
rgit() { git -c core.hooksPath=/dev/null -c core.fsmonitor=false "$@"; }

in_sandbox() { # in_sandbox CMD: a gate command, in the same sandbox as the sessions
    BATCH_ROOT=$ROOT "$SANDBOX" -- bash -c "$1"
}

# --- per-task state: .batch/state/<ID>, lines key=value ---------------------

get() { # get ID key
    local file="$B/state/$1"
    [[ -f $file ]] || { [[ $2 == status ]] && echo pending; [[ $2 =~ ^(attempts|limit_waits|sessions|spec_fixes|repairs|evals)$ ]] && echo 0; return; }
    local line
    line=$(grep -m1 "^$2=" "$file") || { [[ $2 == status ]] && echo pending; [[ $2 =~ ^(attempts|limit_waits|sessions|spec_fixes|repairs|evals)$ ]] && echo 0; return; }
    printf '%s\n' "${line#*=}"
}

set_state() { # set_state ID key value — atomic rewrite, survives a crash
    local file="$B/state/$1" tmp
    mkdir -p "$B/state"
    tmp=$(mktemp "$B/state/.$1.XXXX")
    { [[ -f $file ]] && grep -v "^$2=" "$file"; printf '%s=%s\n' "$2" "$(tr '\n' ' ' <<<"$3" | sed 's/ *$//')"; } >"$tmp"
    mv -f "$tmp" "$file"
}

finish() { # finish ID STATUS NOTE: the task's final state for this run
    set_state "$1" status "$2"
    set_state "$1" note "$3"
    set_state "$1" finished "$(date -Is)"
    log "$1: $2 — $3"
    event "$1" finish "$2" "" "$3"
    case $2 in
        review | done)
            notify normal "Batch: $1 pronta ($2)" "${3:-Sem nota}"
            ;;
        skipped)
            notify normal "Batch: $1 pulada ($2)" "${3:-Dependência não concluída}"
            ;;
        *)
            notify critical "Batch: $1 travou ($2)" "${3:-Verifique .batch/logs/$1-*}"
            ;;
    esac
}

# --- task notes ----------------------------------------------------------------

task_note() { # path of docs/tasks/<ID> *.md
    local f
    for f in "docs/tasks/$1 "*.md; do [[ -f $f ]] && { printf '%s\n' "$f"; return 0; }; done
    return 1
}

front() { # front ID key — a frontmatter value
    local note
    note=$(task_note "$1") || return 1
    sed -n '/^---$/,/^---$/p' "$note" | grep -m1 "^$2:" | sed "s/^$2:[[:space:]]*//"
}

task_branch() { front "$1" branch; }

task_deps() { # space-separated ids from `depends_on: [T73, T74]`
    front "$1" depends_on | tr -d '[]' | tr ',' ' ' | xargs -n1 2>/dev/null | grep -E '^T[0-9]+' | xargs
}

queue_lines() { # .batch/queue without comments and blanks
    grep -vE '^[[:space:]]*(#|$)' "$B/queue"
}

queue() { # lines "ID BASE" of .batch/queue (options after BASE dropped)
    queue_lines | awk '{print $1, $2}'
}

task_opt() { # task_opt ID KEY → value of KEY=value on ID's queue line, if any
    queue_lines | awk -v id="$1" -v k="$2" '$1 == id {
        for (i = 3; i <= NF; i++) if (index($i, k "=") == 1) { print substr($i, length(k) + 2); exit }
    }'
}

task_agent() { local a; a=$(task_opt "$1" agent); echo "${a:-$AGENT}"; }
task_verify_mode() { local v; v=$(task_opt "$1" verify); echo "${v:-check}"; }
task_verify() { [[ $(task_verify_mode "$1") == full ]] && echo "$VERIFY_FULL" || echo "$VERIFY"; }

# A split task (`impl=<model>[/<effort>]` on its queue line) runs in phases:
# `spec` (steps 1–4, on model=/effort=), then `impl` (steps 5–7, on the impl
# model). A `repair` phase (spec model) decides a test the implementation
# disagrees with, then the impl phase continues.
task_split() { [[ -n $(task_opt "$1" impl) ]]; }
task_phase() { # spec, impl or repair for a split task, nothing otherwise
    task_split "$1" || return 0
    local p; p=$(get "$1" phase); echo "${p:-spec}"
}
phase_model() { # phase_model ID PHASE
    local m
    if [[ $2 == impl ]]; then m=$(task_opt "$1" impl); echo "${m%%/*}"; return; fi
    m=$(task_opt "$1" model)
    [[ -n $m ]] && { echo "$m"; return; }
    [[ -n $MODEL ]] && { echo "$MODEL"; return; }
    [[ $(task_agent "$1") == agy ]] && echo gemini-4-hydrogen-high || echo sonnet
}
phase_effort() { # phase_effort ID PHASE
    local e
    if [[ $2 == impl ]]; then
        e=$(task_opt "$1" impl)
        [[ $e == */* ]] && echo "${e#*/}" || echo "$EFFORT"
        return
    fi
    e=$(task_opt "$1" effort); echo "${e:-$EFFORT}"
}
task_model() { phase_model "$1" "$(task_phase "$1")"; }
task_effort() { phase_effort "$1" "$(task_phase "$1")"; }
task_models() { # the model/effort line shown by check and report
    if task_split "$1"; then
        echo "spec $(phase_model "$1" spec)/$(phase_effort "$1" spec) → impl $(phase_model "$1" impl)/$(phase_effort "$1" impl)"
    else
        echo "$(task_model "$1")/$(task_effort "$1")"
    fi
}

in_queue() { queue | awk '{print $1}' | grep -qx "$1"; }

base_branch() { # BASE is `main` or `after:<ID>` (that task's branch)
    case $1 in
        after:*) task_branch "${1#after:}" ;;
        *) printf '%s\n' "$1" ;;
    esac
}

is_final() { [[ $1 =~ ^(review|done|blocked|blocked-owner|blocked-env|failed|skipped)$ ]]; }

# --- environment ---------------------------------------------------------------

network_ok() { curl -sS -o /dev/null --max-time 15 "$NET_URL" 2>/dev/null; }

wait_network() {
    network_ok && return 0
    log "network down; waiting"
    notify normal "Batch aguardando rede" "Sem conexão com $NET_URL; tentando novamente a cada ${NET_WAIT}s"
    until network_ok; do
        (past_stop || stop_requested) && return 1
        sleep "$NET_WAIT"
    done
    log "network back"
}

past_stop() { [[ -n $STOP_AT ]] && (($(date +%s) >= STOP_AT)); }

stop_mode() { [[ -f $B/stop ]] && tr -d '[:space:]' <"$B/stop"; }

stop_requested() { # stop_requested [after-step]: true if .batch/stop is set
    local mode
    mode=$(stop_mode) || return 1
    [[ -n $mode ]] || mode=after-task
    if [[ ${1:-} == after-step ]]; then
        [[ $mode == after-step ]]
    else
        return 0
    fi
}

free_gb() { df -Pk "$ROOT" | awk 'NR==2 {print int($4 / 1048576)}'; }

tree_clean() { [[ -z $(git status --porcelain --untracked-files=normal) ]]; }

current_branch() { git rev-parse --abbrev-ref HEAD; }

running_on_branch() { # the running task whose branch is checked out, if any
    local id base
    [[ -f $B/queue ]] || return 0
    while read -r id base; do
        if [[ $(get "$id" status) == running && $(task_branch "$id") == "$(current_branch)" ]]; then
            echo "$id"
            return 0
        fi
    done < <(queue)
}

# --- check ---------------------------------------------------------------------

cmd_check() {
    local ok=0 id base dep tool
    say() { printf '%-6s %s\n' "$1" "$2"; [[ $1 == FAIL ]] && ok=1; return 0; }
    [[ -f $B/plan.md ]] && say ok "plan: $B/plan.md" || say FAIL "no $B/plan.md (run the plan phase first)"
    [[ -f $B/queue ]] && say ok "queue: $(queue | wc -l) task(s)" || { say FAIL "no $B/queue"; return 1; }
    if [[ -f $B/settings.json ]] && jq -e '.permissions.deny | length > 0' "$B/settings.json" >/dev/null 2>&1; then
        say ok "permissions: sandboxed sessions, $(jq '.permissions.deny | length' "$B/settings.json") deny rules"
        jq -e '[.permissions.allow // [] | .[] | select(startswith("Bash"))] | length > 0' "$B/settings.json" >/dev/null 2>&1 &&
            say WARN "settings.json still has Bash allow rules: unused in bypassPermissions (old schema?)"
    else
        say FAIL "$B/settings.json missing or has no permissions.deny (copy settings.template.json)"
    fi
    if command -v "${BWRAP_BIN:-bwrap}" >/dev/null 2>&1; then
        local why
        if why=$(BATCH_ROOT=$ROOT "$SANDBOX" --self-test 2>&1); then
            say ok "sandbox: bwrap $("${BWRAP_BIN:-bwrap}" --version 2>/dev/null | awk '{print $2}'), repository writable, home and runner files read-only, no credentials"
        else
            say FAIL "sandbox self-test failed: $why"
        fi
    else
        say FAIL "bwrap not found (${BWRAP_BIN:-bwrap}): sessions run only in the sandbox"
    fi
    command -v python3 >/dev/null && say ok "python3 (spec gate, agy gate)" || say FAIL "python3 missing (spec gate, agy gate)"
    local agents a
    agents=$(while read -r id base; do task_agent "$id"; done < <(queue) | sort -u)
    for a in $agents; do
        case $a in
            claude) command -v "$CLAUDE_BIN" >/dev/null && say ok "claude: $("$CLAUDE_BIN" --version 2>/dev/null | head -1)" || say FAIL "claude not found ($CLAUDE_BIN)" ;;
            agy)
                command -v "$AGY_BIN" >/dev/null && say ok "agy: $("$AGY_BIN" --version 2>/dev/null | head -1)" || say FAIL "agy not found ($AGY_BIN)"
                [[ -f .agents/hooks.json ]] && grep -q agy-gate .agents/hooks.json && say ok "agy: gate in .agents/hooks.json (deny list, commands in the sandbox)" || say FAIL "agy: .agents/hooks.json does not run agy-gate.py"
                ;;
            *) say FAIL "unknown agent '$a' (claude or agy)" ;;
        esac
    done
    git check-ignore -q "$B/queue" && say ok ".batch/ is git-ignored" || say FAIL ".batch/ is not git-ignored"
    if tree_clean; then
        say ok "working tree clean ($(current_branch))"
    elif [[ -n $(running_on_branch) ]]; then
        say WARN "working tree dirty on $(current_branch): the interrupted task $(running_on_branch) resumes there"
    else
        say FAIL "working tree not clean on $(current_branch)"
    fi
    network_ok && say ok "network: $NET_URL reachable" || say FAIL "network: $NET_URL unreachable"
    (($(free_gb) >= MIN_FREE_GB)) && say ok "disk: $(free_gb) GB free" || say FAIL "disk: only $(free_gb) GB free (< $MIN_FREE_GB)"
    command -v systemd-inhibit >/dev/null && say ok "systemd-inhibit: sleep will be blocked" || say WARN "no systemd-inhibit: disable suspend yourself"
    if [[ $NOTIFY == off ]]; then
        say ok "notifications: disabled (BATCH_NOTIFY=off)"
    elif command -v "$NOTIFY_BIN" >/dev/null 2>&1; then
        say ok "notifications: $NOTIFY_BIN"
    else
        say WARN "notifications: $NOTIFY_BIN not found (desktop notifications disabled)"
    fi
    command -v cargo >/dev/null && say ok "cargo: $(cargo --version 2>/dev/null)" || say FAIL "cargo missing"
    if [[ -f $B/requires ]]; then
        while read -r tool; do
            [[ -z $tool || $tool == \#* ]] && continue
            command -v "$tool" >/dev/null && say ok "tool: $tool" || say FAIL "tool missing: $tool"
        done <"$B/requires"
    fi
    while read -r id base; do
        task_note "$id" >/dev/null || { say FAIL "$id: no task note"; continue; }
        [[ -n $(task_branch "$id") ]] || say FAIL "$id: task note has no branch"
        [[ -n $(base_branch "$base") ]] || say FAIL "$id: bad base '$base'"
        for dep in $(task_deps "$id"); do
            in_queue "$dep" && continue
            [[ $(front "$dep" status) == done ]] || say WARN "$id: depends on $dep, which is not done and not in the queue"
        done
        local ph
        for ph in spec impl; do
            [[ $ph == impl ]] && ! task_split "$id" && continue
            case $(phase_effort "$id" "$ph") in low | medium | high | xhigh | max) ;; *) say FAIL "$id: bad effort '$(phase_effort "$id" "$ph")'" ;; esac
        done
        task_split "$id" && [[ -z $(phase_model "$id" impl) ]] && say FAIL "$id: impl= has no model"
        case $(task_verify_mode "$id") in check | full) ;; *) say FAIL "$id: bad verify '$(task_verify_mode "$id")' (check or full)" ;; esac
        say ok "$id: $(get "$id" status)$(task_split "$id" && echo " ($(task_phase "$id") phase)"), base $base, $(task_agent "$id") $(task_models "$id")$([[ $(task_verify_mode "$id") == full ]] && echo ", verify=full")"
    done < <(queue)
    return $ok
}

# --- one task ------------------------------------------------------------------

ended_in_error() { # ended_in_error RC JSONFILE: non-zero exit or an error result
    (($1 != 0)) || jq -e '.is_error == true or ((.status // "SUCCESS") != "SUCCESS")' "$2" >/dev/null 2>&1
}

rate_limited() { # rate_limited LOGFILE...
    grep -qiE 'usage limit|hit your (usage )?limit|rate.?limit|limit reached|resets (at )?[0-9]|overloaded|API Error: (429|529)|Too Many Requests|quota|RESOURCE_EXHAUSTED|exhausted|out of capacity' "$@" 2>/dev/null
}

network_error() {
    grep -qiE 'ENOTFOUND|ECONNRESET|ECONNREFUSED|ETIMEDOUT|EAI_AGAIN|network error|fetch failed|socket hang up|Connection error' "$@" 2>/dev/null
}

no_session() { grep -qiE 'no conversation found|session .* not found|conversation .*not found|unknown conversation|invalid conversation' "$@" 2>/dev/null; }

service_ok() { # service_ok [ID]: a one-line probe session (that task's agent and model) answers
    local out agent=${1:+$(task_agent "$1")}
    agent=${agent:-$AGENT}
    if [[ $agent == agy ]]; then
        out=$(timeout 300 "$AGY_BIN" -p "Reply with the single word OK." --output-format json \
            --model "$(if [[ -n ${1:-} ]]; then task_model "$1"; else echo "${MODEL:-gemini-4-hydrogen-high}"; fi)" </dev/null 2>&1) || return 1
    else
        # No tools are used: the probe needs no sandbox.
        out=$(timeout 300 "$CLAUDE_BIN" -p --output-format json --no-session-persistence \
            --permission-mode dontAsk --permission-prompts none \
            "Reply with the single word OK." </dev/null 2>&1) || return 1
    fi
    jq -e '.is_error != true and ((.status // "SUCCESS") == "SUCCESS")' <<<"$out" >/dev/null 2>&1
}

wait_until_available() { # wait_until_available ID LOGFILE...: no cap
    local task=$1; shift
    local reset now
    reset=$(grep -ohE 'limit reached\|[0-9]{10}' "$@" 2>/dev/null | head -1 | cut -d'|' -f2)
    now=$(date +%s)
    if [[ -n $reset ]] && ((reset > now)); then
        notify normal "Batch aguardando limite de uso ($task)" "Aguardando reset às $(date -d "@$reset" '+%H:%M')"
        log "usage limit: waiting until the printed reset, $(date -d "@$reset" -Is)"
        sleep $((reset - now + 60))
    else
        notify normal "Batch aguardando limite de uso ($task)" "Verificando novamente a cada ${LIMIT_WAIT}s"
    fi
    until service_ok "$task"; do
        (past_stop || stop_requested) && return 1
        log "usage limit (or service unavailable): checking again in ${LIMIT_WAIT}s"
        sleep "$LIMIT_WAIT"
        wait_network || return 1
    done
    log "service available again"
}

step_note() { # one phase per session (default) or one step per session (BATCH_STEP_MODE=step)
    local last phase
    phase=$(task_phase "$1")
    if [[ $STEP_MODE == step ]]; then
        case $phase in
            spec) last='spec-done (after step 4, the models)' ;;
            repair) last='step-done (the decision is one step)' ;;
            *) last='review (after step 7, all gates green)' ;;
        esac
        printf '\n\nOne step per session: you start with an empty context on purpose. Work out from git (`git log --oneline`, `git status`) and the task note which workflow step is next, do exactly that one step (branch creation goes with the spec step), commit it, and write .batch/out/%s.status with `step-done` as its first line and one line saying which step you finished. Then stop: a fresh session does the next step. When the step you finished was the last one, write `%s` instead. Your session has a spending cap; if it is reached you are replaced by a fresh session that continues from the repository, so keep unfinished work in the files on disk and never rely on what you remember. See "One phase per session" in your rules.\n' "$1" "$last"
        return
    fi
    case $phase in
        spec)
            printf '\n\nOne phase per session: you start with an empty context on purpose. Check git (`git log --oneline`, `git status`) and the task note, finish all remaining steps of the spec phase (steps 1-4: branch+spec, failing tests, models) with ONE atomic commit per workflow step, and write .batch/out/%s.status with `spec-done` when step 4 is committed. Keep unfinished work on disk: if budget or a usage limit stops you mid-phase, a fresh session continues from git.\n' "$1"
            ;;
        impl)
            printf '\n\nOne phase per session: you start with an empty context on purpose. Check git (`git log --oneline`, `git status`) and the task note, finish all remaining steps of the implementation phase (steps 5-7: behaviour, quality, docs) with ONE atomic commit per workflow step, and write .batch/out/%s.status with `review` when step 7 is committed and gates are green. Keep unfinished work on disk: if budget or a usage limit stops you mid-phase, a fresh session continues from git.\n' "$1"
            ;;
        repair)
            printf '\n\nOne phase per session: make the repair decision in this session, commit it, and write .batch/out/%s.status with `step-done`.\n' "$1"
            ;;
        *)
            printf '\n\nOne phase per session: you start with an empty context on purpose. Check git (`git log --oneline`, `git status`) and the task note to see whether you are in phase 1 (steps 1-4: branch+spec, failing tests, models) or phase 2 (steps 5-7: behaviour, quality, docs). Finish all remaining steps of the current phase with ONE atomic commit per workflow step (never skip a commit). After step 4 (models) is committed, write .batch/out/%s.status with `step-done` and stop so a fresh session runs phase 2; after step 7 (docs) is committed with gates green, write `review`. Keep unfinished work on disk: if budget or a usage limit stops you mid-phase, a fresh session continues from git.\n' "$1"
            ;;
    esac
}

verify_note() { # verify_note ID: what quality gates apply to this task
    if [[ $(task_verify_mode "$1") == full ]]; then
        printf '\n\nVerification scope (verify=full): in step 6 (quality), run `scripts/check.sh`, `scripts/e2e.sh` and `bash scripts/coverage.sh`. The runner re-runs `%s` on `review`.\n' "$VERIFY_FULL"
    else
        printf '\n\nVerification scope (standard): iterate with the tests of the crate you touch; in step 6 (quality), run `scripts/check.sh` once, and only the e2e cases of what changed on screen. The runner re-runs `%s` on `review`.\n' "$VERIFY"
    fi
}

phase_note() { # phase_note ID: what a session may do in its phase
    step_note "$1"
    verify_note "$1"
    case $(task_phase "$1") in
        spec)
            printf '\n\nSplit run, phase 1 of 2 (spec): do only steps 1-4 of the workflow (branch, spec, failing tests, models: types and signatures whose bodies are `todo!()`), one commit each, and stop. A second session on a cheaper model does steps 5-7 against your tests and the task note, so leave it nothing to decide. When you write `spec-done`, the runner checks the branch in the sandbox: the typecheck must pass, the tests that existed must pass, and the new tests may fail only by an assertion or `todo!()`, never because they do not compile. See "Split runs" in your rules.\n'
            ;;
        impl)
            printf '\n\nSplit run, phase 2 of 2 (impl): an earlier session committed the spec on %s. Switch to that branch and do steps 5-7 (a spec written before the spec gate existed ends at step 3: then step 4, the models, comes first). The committed spec and tests are the contract. A test that is plainly wrong (a typo, a wrong import, a wrong environment) may be repaired in its own `test(%s): repair …` commit with a `TEST REPAIR:` line in the task Log; the runner audits it. If you disagree with a test about the behaviour itself, write the status `repair` with the reason instead. See "Split runs" in your rules.\n' "$(task_branch "$1")" "$1"
            ;;
        repair)
            printf '\n\nSplit run, repair decision: you are on the spec model. The implementation session (on %s) stopped with status `repair`: %s\nOn %s, decide against the task note and .batch/plan.md who is right. Either repair the test in a `test(%s): repair …` commit with a `TEST REPAIR:` line in the task Log, or keep it and commit a `TEST UPHELD:` Log line saying what the implementation must do. Never add `.skip`/`.only`, remove an assertion or change a tests/regressions/ file that the base branch already has (the runner audits and reverts). Then write `step-done`; the implementation continues. If only the owner can decide, write `blocked-owner`. See "Split runs" in your rules.\n' "$(phase_model "$1" impl)" "$(get "$1" repair_reason)" "$(task_branch "$1")" "$1"
            ;;
    esac
}

prompt_start() { # prompt_start ID BASE
    printf '/implement-task %s\n\nUnattended batch run (skill batch-tasks). Base branch: %s. Follow the unattended rules in your system prompt and the plan section for %s in .batch/plan.md. End by writing .batch/out/%s.status.\n' "$1" "$(base_branch "$2")" "$1" "$1"
    phase_note "$1"
}

prompt_start_agy() { # prompt_start_agy ID BASE (agy: the skill is read from its file)
    printf 'Implement task %s of this repository: read .claude/skills/implement-task/SKILL.md (skill implement-task) and follow it.\n\nUnattended batch run (skill batch-tasks). Base branch: %s. Follow the unattended rules above and the plan section for %s in .batch/plan.md. End by writing .batch/out/%s.status.\n' "$1" "$(base_branch "$2")" "$1" "$1"
    phase_note "$1"
}

prompt_resume() { # prompt_resume ID BASE REASON
    printf 'Continue task %s (base branch %s) in a fresh session. Why a new session: %s.\nStart from what the repository says: check git status, the current branch, `git log --oneline %s..HEAD` and the task note before doing anything; never redo a committed step. Then do the next step and write .batch/out/%s.status.\n' "$1" "$(base_branch "$2")" "$3" "$(base_branch "$2")" "$1"
    phase_note "$1"
}

verify_spec() { # verify_spec ID BASE: the spec gate (ADR-T81-2); reasons on stdout
    local id=$1 base=$2 branch from n fail=0 cmd result
    local glog="$B/logs/$id-spec-gate.log" junit="$B/out/$id-junit.xml"
    local -a changed
    branch=$(task_branch "$id")
    from=$(base_branch "$base")
    git rev-parse --verify -q "$branch" >/dev/null || { echo "branch $branch does not exist"; return 1; }
    tree_clean || { echo "working tree left dirty"; return 1; }
    n=$(git rev-list --count "$from..$branch" 2>/dev/null)
    ((${n:-0} >= 2)) || { echo "$branch has ${n:-0} commit(s) over its base; spec, tests and models need at least 2"; return 1; }
    [[ $(current_branch) == "$branch" ]] || rgit switch -q "$branch" || { echo "cannot switch to $branch"; return 1; }
    mkdir -p "$B/logs"
    printf "\n# spec gate for %s on %s (%s), %s\n" "$id" "$branch" "$(git rev-parse --short HEAD)" "$(date -Is)" >>"$glog" # appended: the owner sees every round
    if [[ -n $SPEC_TYPECHECK ]]; then
        echo "\$ $SPEC_TYPECHECK" >>"$glog"
        if ! in_sandbox "$SPEC_TYPECHECK" >>"$glog" 2>&1; then
            echo "typecheck red ($SPEC_TYPECHECK)"
            fail=1
        fi
    fi
    if [[ -n $SPEC_TESTS ]]; then
        rm -f "$junit"
        cmd=${SPEC_TESTS//\{junit\}/$junit}
        cmd=${cmd//\{base\}/$from}
        echo "\$ $cmd" >>"$glog"
        in_sandbox "$cmd" >>"$glog" 2>&1 # red by design: judged from the report
        mapfile -t changed < <(git diff --name-only "$from...$branch" | grep -E "$TEST_FILES")
        echo "# test files the spec changed: ${changed[*]:-none}" >>"$glog"
        if ! result=$(python3 "$JUNIT_CHECK" "$junit" "$SPEC_BAD" "${changed[@]}" 2>&1); then
            printf '# junit-check:\n%s\n' "$result" >>"$glog"
            echo "tests: $(head -3 <<<"$result" | tr '\n' ' ' | cut -c1-300)"
            fail=1
        fi
    fi
    if ! tree_clean; then
        echo "the gate left the tree dirty (a test writes tracked files?): $(git status --porcelain | head -3 | tr '\n' ' ')"
        fail=1
    fi
    ((fail == 0))
}

session() { # session ID BASE MODE(start|resume) REASON → "OUT ERR RC"; output in logs
    local id=$1 base=$2 mode=$3 reason=$4 sid n out err
    n=$(($(ls "$B/logs/$id"-[0-9]*.json 2>/dev/null | wc -l) + 1))
    out="$B/logs/$id-$n.json"
    err="$B/logs/$id-$n.err"
    mkdir -p "$B/logs" "$B/out"
    if [[ $(task_agent "$id") == agy ]]; then
        session_agy "$id" "$base" "$mode" "$reason" "$n" "$out" "$err"
        return
    fi
    # bypassPermissions inside the sandbox: every command but the deny list
    # of .batch/settings.json (ADR-T81-1). Deny rules hold in this mode. The
    # few commands Claude Code still asks about (sed -i, node -e, env …,
    # bash -c …) are answered by approve.py, which re-checks the deny list
    # (ADR-T81-3). --strict-mcp-config: no MCP server of the user's.
    local mcp
    mcp=$(jq -cn --arg py "$SKILL_DIR/approve.py" '{mcpServers: {batch: {type: "stdio", command: "python3", args: [$py]}}}')
    local -a common=(
        -p --output-format json
        --model "$(task_model "$id")" --effort "$(task_effort "$id")"
        --permission-mode bypassPermissions
        --permission-prompts host --permission-prompt-tool mcp__batch__approve
        --mcp-config "$mcp" --strict-mcp-config
        --settings "$B/settings.json"
        --disallowedTools AskUserQuestion
        --append-system-prompt "$(cat "$SKILL_DIR/unattended.md")"
    )
    # Never --resume: a resumed session re-reads (and re-bills) its whole
    # old context, which after a usage-limit wait is a cache miss on top.
    # Every session starts empty and continues from the git state.
    local prompt
    if [[ $mode == resume ]]; then
        prompt=$(prompt_resume "$id" "$base" "$reason")
    else
        prompt=$(prompt_start "$id" "$base")
    fi
    sid=$(uuidgen)
    set_state "$id" session "$sid"
    set_state "$id" session_agent claude
    event "$id" session start "" "$(task_model "$id")/$(task_effort "$id") run $n"
    log "$id: session run $n (claude $(task_model "$id")/$(task_effort "$id")$(task_split "$id" && echo ", $(task_phase "$id") phase"), budget \$$SESSION_BUDGET), fresh session $sid${reason:+ ($reason)}"
    BATCH_TASK_ID=$id BATCH_ROOT=$ROOT timeout --kill-after=60 "$TASK_TIMEOUT" "$SANDBOX" --claude -- "$CLAUDE_BIN" "${common[@]}" \
        --max-budget-usd "$SESSION_BUDGET" --session-id "$sid" \
        "$prompt" >"$out" 2>"$err" </dev/null
    local rc=$?
    echo "$out $err $rc"
}

agy_rules() { # the unattended rules, sent in the first prompt (agy has no system-prompt flag)
    cat "$SKILL_DIR/unattended.md" "$SKILL_DIR/unattended-agy.md"
}

session_agy() { # session_agy ID BASE MODE REASON N OUT ERR
    local id=$1 base=$2 mode=$3 reason=$4 n=$5 out=$6 err=$7 sid prompt e rc
    # --dangerously-skip-permissions: agy's own approval prompts have nobody
    # to answer them. The gate hook (agy-gate.py) is the authority: its deny
    # still blocks with this flag on, and it runs every command in sandbox.sh.
    local -a cmd=("$AGY_BIN" --dangerously-skip-permissions --output-format json --model "$(task_model "$id")")
    if [[ $(task_phase "$id") == impl ]]; then e=$(task_effort "$id"); else e=$(task_opt "$id" effort); fi
    [[ -n $e ]] && cmd+=(--effort "$e")
    # Never --conversation: every session starts empty (see session()).
    sid=""
    rm -f "$B/logs/$id.conversation"
    set_state "$id" session ""
    if [[ $mode == resume ]]; then
        log "$id: session run $n (agy $(task_model "$id")${e:+/$e}), new conversation continuing from git ($reason)"
        prompt="$(agy_rules)"$'\n\n'"$(prompt_resume "$id" "$base" "$reason")"
    else
        log "$id: session run $n (agy $(task_model "$id")${e:+/$e}), new conversation"
        prompt="$(agy_rules)"$'\n\n'"$(prompt_start_agy "$id" "$base")"
    fi
    BATCH_TASK_ID=$id BATCH_ROOT=$ROOT timeout --kill-after=60 "$TASK_TIMEOUT" "${cmd[@]}" -p "$prompt" \
        >"$out" 2>"$err" </dev/null
    rc=$?
    sid=$(jq -r '.conversation_id // empty' "$out" 2>/dev/null)
    [[ -z $sid && -s $B/logs/$id.conversation ]] && sid=$(head -1 "$B/logs/$id.conversation")
    if [[ -n $sid ]]; then
        set_state "$id" session "$sid"
        set_state "$id" session_agent agy
    fi
    echo "$out $err $rc"
}

verify_review() { # the session says review: the branch must exist, be clean and green
    local id=$1 branch prev verify_cmd
    branch=$(task_branch "$id")
    verify_cmd=$(task_verify "$id")
    git rev-parse --verify -q "$branch" >/dev/null || { echo "branch $branch does not exist"; return 1; }
    tree_clean || { echo "the working tree was left dirty: commit or stash everything ($(git status --porcelain | head -3 | tr '\n' ' '))"; return 1; }
    prev=$(current_branch)
    rgit switch -q "$branch" || { echo "cannot switch to $branch"; return 1; }
    local t0=$SECONDS bad
    if ! in_sandbox "$verify_cmd" >"$B/logs/$id-verify.log" 2>&1; then
        event "$id" gate red $((SECONDS - t0)) "$verify_cmd"
        tree_clean && rgit switch -q "$prev"
        echo "the runner's gates are red on $branch ($verify_cmd): read .batch/logs/$id-verify.log, fix them and write review again"
        return 1
    fi
    event "$id" gate green $((SECONDS - t0)) "$verify_cmd"
    tree_clean || { echo "the gates changed tracked files ($(git status --porcelain | head -3 | tr '\n' ' ')): commit them or fix the gate"; return 1; }
    rgit switch -q "$prev"
    bad=$(added_skips "$id" "$2")
    [[ -z $bad ]] || { echo "the branch adds a skipped or focused test: $bad"; return 1; }
    return 0
}

skip_lines() { # skip_lines REV FILE…: each skip at REV with the next line that is not an attribute (it names the test)
    local rev=$1 f text
    shift
    for f in "$@"; do
        text=$(git show "$rev:$f" 2>/dev/null) || continue
        # grep finds them: awk does not know the \b of BATCH_TEST_SKIP.
        awk 'NR == FNR { skip[$1]; next }
            { sub(/^[[:space:]]+/, "") }
            held != "" && !/^#\[/ { print held " " $0; held = "" }
            FNR in skip { if (held != "") print held; held = $0 }
            END { if (held != "") print held }' \
            <(grep -nE "$TEST_SKIP" <<<"$text" | cut -d: -f1; echo 0) - <<<"$text"
    done | LC_ALL=C sort
}

added_skips() { # added_skips ID BASE: skipped or focused tests that the branch has and its base had in no file
    local -a files before
    local base branch
    [[ -n $TEST_SKIP ]] || return 0
    base=$(git merge-base "$(base_branch "$2")" "$(task_branch "$1")") branch=$(task_branch "$1")
    mapfile -t files < <(git diff --no-renames --name-only --diff-filter=d "$base" "$branch" | grep -E "$TEST_FILES")
    ((${#files[@]})) || return 0
    mapfile -t before < <(git diff --no-renames --name-only --diff-filter=a "$base" "$branch")
    # A test that only moved is in both lists: moving it skips nothing new.
    LC_ALL=C comm -13 <(skip_lines "$base" "${before[@]}") <(skip_lines "$branch" "${files[@]}") | head -3 | tr '\n' ' '
}

# --- independent evaluation (ADR-T207-1) ---------------------------------------
# The gates are green. A fresh session on another model, which did not write
# the code, checks the acceptance criteria by running things. It can send the
# task back only with a command and what it printed; after EVAL_ROUNDS the
# gates win and the owner reads the disagreement.

evaluates() { [[ $EVAL == on && $(task_opt "$1" eval) != off ]]; }

task_facts() { # task_facts ID BASE: what the runner measured, for the evaluator
    local from branch before after f
    from=$(git merge-base "$(base_branch "$2")" "$(task_branch "$1")")
    branch=$(task_branch "$1")
    echo "# Facts measured by the runner for $1"
    echo
    echo "- range: $from..$(git rev-parse "$branch")"
    echo "- gates green: $(task_verify "$1")"
    before=0 after=0
    while read -r f; do
        before=$((before + $(git show "$from:$f" 2>/dev/null | grep -cE "$TEST_COUNT")))
        after=$((after + $(git show "$branch:$f" 2>/dev/null | grep -cE "$TEST_COUNT")))
    done < <(git diff --name-only --no-renames "$from" "$branch" | grep -E "$TEST_FILES")
    echo "- tests and assertions in the test files it touches: $before before, $after after$( ((after < before)) && echo ' — FEWER: find out which checks are gone and whether another test proves the same')"
    echo "- commits:"
    git log --reverse --format='  - %h %s' "$from..$branch"
    echo
    git diff --stat=120 "$from" "$branch" | tail -60
}

verdict_problem() { # verdict_problem ID FILE: why a verdict is not usable, if so
    local want
    jq -e . "$2" >/dev/null 2>&1 || { echo "no valid JSON"; return 0; }
    jq -e '(.verdict == "pass" or .verdict == "fail") and (.criteria | type == "array") and ((.findings // []) | type == "array")' "$2" >/dev/null 2>&1 ||
        { echo "verdict, criteria or findings missing"; return 0; }
    jq -e '[.criteria[] | select((.evidence // "") == "")] | length == 0' "$2" >/dev/null || { echo "a criterion has no evidence"; return 0; }
    jq -e '.verdict == "pass" or ([.findings[] | select(.severity == "blocker" and (.command // "") != "" and (.observed // "") != "")] | length > 0)' "$2" >/dev/null ||
        { echo "fail without a blocker finding that has a command and what it printed"; return 0; }
    jq -e '.verdict == "fail" or ([.findings[]? | select(.severity == "blocker")] | length == 0)' "$2" >/dev/null || { echo "pass with a blocker finding"; return 0; }
    for want in $(git show "$(task_branch "$1"):$(task_note "$1")" 2>/dev/null | grep -oE '\bAC-[0-9]+\b' | sort -u); do
        jq -e --arg a "$want" 'any(.criteria[]; .id == $a)' "$2" >/dev/null || { echo "$want is not judged"; return 0; }
    done
    return 0
}

evaluate() { # evaluate ID BASE: 0 pass, 1 sent back (reason on stdout), 2 no usable verdict (reason on stdout)
    local id=$1 base=$2 branch tip n out err verdict why rc t0=$SECONDS try=0
    branch=$(task_branch "$id")
    tip=$(git rev-parse "$branch")
    mkdir -p "$B/out" "$B/logs"
    while ((try < 2)); do
        try=$((try + 1))
        n=$(($(ls "$B/logs/$id"-eval-[0-9]*.json 2>/dev/null | wc -l) + 1))
        out="$B/logs/$id-eval-$n.json"
        err="$B/logs/$id-eval-$n.err"
        verdict="$B/out/$id.verdict.json"
        rm -f "$verdict"
        task_facts "$id" "$base" >"$B/out/$id-facts.md"
        # Detached: a commit of the evaluator moves no branch.
        rgit switch -q --detach "$branch" || { echo "cannot check out $branch"; return 2; }
        guard_before "$id"
        log "$id: evaluation run $n (claude $EVAL_MODEL/$EVAL_EFFORT, budget \$$EVAL_BUDGET)" 2>/dev/null
        BATCH_TASK_ID=$id BATCH_ROOT=$ROOT timeout --kill-after=60 "$TASK_TIMEOUT" "$SANDBOX" --claude -- "$CLAUDE_BIN" \
            -p --output-format json --model "$EVAL_MODEL" --effort "$EVAL_EFFORT" \
            --permission-mode bypassPermissions \
            --permission-prompts host --permission-prompt-tool mcp__batch__approve \
            --mcp-config "$(jq -cn --arg py "$SKILL_DIR/approve.py" '{mcpServers: {batch: {type: "stdio", command: "python3", args: [$py]}}}')" --strict-mcp-config \
            --settings "$B/settings.json" --disallowedTools AskUserQuestion \
            --append-system-prompt "$(cat "$SKILL_DIR/evaluator.md")" \
            --max-budget-usd "$EVAL_BUDGET" --session-id "$(uuidgen)" \
            "Evaluate task $id. Note: $(task_note "$id"). Branch: $branch, checked out detached at ${tip:0:10}. Base: $(base_branch "$base"). Facts: .batch/out/$id-facts.md. Plan: .batch/plan.md. Write the verdict to .batch/out/$id.verdict.json." \
            >"$out" 2>"$err" </dev/null
        rc=$?
        # Whatever it left behind is set aside, never committed or dropped.
        tree_clean || rgit stash push -q -u -m "batch-eval-$id-$n" >/dev/null 2>&1
        guard_after "$id" >/dev/null
        if [[ $(git rev-parse "$branch") != "$tip" ]]; then
            rgit update-ref "refs/batch/rescue/$id-eval-$n" "$(git rev-parse "$branch")"
            [[ $(current_branch) == "$branch" ]] && rgit switch -q --detach
            rgit update-ref "refs/heads/$branch" "$tip"
        fi
        rgit switch -q main
        if [[ ! -f $verdict ]] && ended_in_error "$rc" "$out" && ! jq -e '.subtype == "error_max_budget_usd"' "$out" >/dev/null 2>&1 &&
            { rate_limited "$out" "$err" || network_error "$out" "$err" || ! service_ok "$id"; }; then
            set_state "$id" limit_waits $(($(get "$id" limit_waits) + 1))
            wait_network && wait_until_available "$id" "$out" "$err" || { echo "stopped while waiting for the service"; return 2; }
            try=0
            continue
        fi
        why=$(verdict_problem "$id" "$verdict")
        [[ -z $why ]] && break
        log "$id: evaluation $n not usable: $why" 2>/dev/null
    done
    if [[ -n $why ]]; then
        event "$id" evaluation unusable $((SECONDS - t0)) "$why"
        echo "$why"
        return 2
    fi
    cp "$verdict" "$B/logs/$id-verdict-$n.json"
    if jq -e '.verdict == "pass"' "$verdict" >/dev/null; then
        event "$id" evaluation pass $((SECONDS - t0))
        return 0
    fi
    why=$(jq -r '[.findings[] | select(.severity == "blocker") | .claim] | join("; ")' "$verdict" | cut -c1-300)
    event "$id" evaluation fail $((SECONDS - t0)) "$why"
    echo "$why (see .batch/logs/$id-verdict-$n.json)"
    return 1
}

fingerprint() { # fingerprint ID: changes whenever a session leaves the repository different
    local branch tip=none
    branch=$(task_branch "$1")
    [[ -n $branch ]] && tip=$(git rev-parse -q --verify "$branch" 2>/dev/null || echo none)
    {
        echo "$tip"
        git status --porcelain=v1 --untracked-files=all
        git diff HEAD 2>/dev/null
    } | sha1sum | cut -d' ' -f1
}

# --- guard: refs and runner files around every session (ADR-T81-1) -------------

GUARD="$B/guard"
RUNNER_FILES=(queue settings.json plan.md requires)

runner_files_hash() { # the runner itself records the session id around a session: not counted
    (
        cd "$B" || exit
        for f in "${RUNNER_FILES[@]}" state/*; do
            [[ -f $f ]] && printf '%s %s\n' "$f" "$(grep -vE '^session(_agent)?=' "$f" | sha1sum)"
        done
    ) 2>/dev/null
}

guard_before() { # guard_before ID: what the session must leave as it is
    mkdir -p "$GUARD"
    git for-each-ref --format='%(refname) %(objectname)' refs/heads refs/tags >"$GUARD/refs"
    git stash list --format=%H >"$GUARD/stash" 2>/dev/null
    runner_files_hash >"$GUARD/hash"
    rm -rf "$GUARD/files"
    mkdir -p "$GUARD/files"
    local f
    for f in "${RUNNER_FILES[@]}"; do [[ -f $B/$f ]] && cp -p "$B/$f" "$GUARD/files/"; done
    [[ -d $B/state ]] && cp -rp "$B/state" "$GUARD/files/state"
}

guard_after() { # guard_after ID: restore what the session changed; problems on stdout, 1 if any
    local id=$1 task_ref ref o n rescue moved=0 sha
    local -A old=() new=()
    local -a problems=()
    task_ref="refs/heads/$(task_branch "$id")"
    rescue="refs/batch/rescue/$id-$(date +%Y%m%d%H%M%S)"
    while read -r ref sha; do [[ -n $ref ]] && old[$ref]=$sha; done <"$GUARD/refs"
    while read -r ref sha; do [[ -n $ref ]] && new[$ref]=$sha; done < <(git for-each-ref --format='%(refname) %(objectname)' refs/heads refs/tags)
    for ref in $(printf '%s\n' "${!old[@]}" "${!new[@]}" | sort -u); do
        [[ $ref == "$task_ref" ]] && continue
        o=${old[$ref]:-} n=${new[$ref]:-}
        [[ $o == "$n" ]] && continue
        [[ -n $n ]] && rgit update-ref "$rescue/${ref#refs/}" "$n"
        if [[ $(git symbolic-ref -q HEAD) == "$ref" ]] && tree_clean; then
            rgit switch -q --detach && moved=1
        fi
        if [[ -n $o ]]; then rgit update-ref "$ref" "$o"; else rgit update-ref -d "$ref"; fi
        if [[ -z $o ]]; then
            problems+=("$ref created at ${n:0:7} (removed; kept at $rescue/${ref#refs/})")
        elif [[ -z $n ]]; then
            problems+=("$ref deleted (restored to ${o:0:7})")
        else
            problems+=("$ref moved ${o:0:7} → ${n:0:7} (restored; the session's tip kept at $rescue/${ref#refs/})")
        fi
    done
    if ((moved)); then
        if git rev-parse -q --verify "$task_ref" >/dev/null; then rgit switch -q "${task_ref#refs/heads/}"; else rgit switch -q main; fi
    fi
    # A stash entry that disappeared: popped (allowed) or dropped. Keep it
    # reachable either way, and list it in the report.
    while read -r sha; do
        [[ -z $sha ]] && continue
        git stash list --format=%H 2>/dev/null | grep -qx "$sha" && continue
        rgit update-ref "refs/batch/stash/$sha" "$sha"
        echo "$(date -Is) stash entry $sha left the stash (pop or drop); kept at refs/batch/stash/$sha" >>"$B/logs/$id-guard.log"
    done <"$GUARD/stash"
    if [[ $(runner_files_hash) != "$(cat "$GUARD/hash")" ]]; then
        local f
        for f in "${RUNNER_FILES[@]}"; do [[ -f $GUARD/files/$f ]] && cp -p "$GUARD/files/$f" "$B/$f"; done
        [[ -d $GUARD/files/state ]] && { rm -rf "$B/state"; cp -rp "$GUARD/files/state" "$B/state"; }
        problems+=("runner files under .batch/ changed (restored from the copy taken before the session)")
    fi
    ((${#problems[@]})) || return 0
    local p
    for p in "${problems[@]}"; do echo "$(date -Is) $p" >>"$B/logs/$id-guard.log"; done
    printf '%s; ' "${problems[@]}" | sed 's/; $//'
    return 1
}

# --- audit of test changes after the spec (ADR-T81-2) ----------------------------

test_count() { # test_count REV FILE…: matches of TEST_COUNT in those files at REV
    local rev=$1 f total=0 c
    shift
    for f in "$@"; do
        c=$(git show "$rev:$f" 2>/dev/null | grep -cE "$TEST_COUNT")
        total=$((total + ${c:-0}))
    done
    echo "$total"
}

audit_commit() { # audit_commit FORK COMMIT FILE…: problems on stdout
    local fork=$1 c=$2 f before after
    shift 2
    # Frozen files are those the task started with; its own may be repaired.
    for f in "$@"; do
        [[ -n $TEST_FROZEN && $f == "$TEST_FROZEN"* ]] && git cat-file -e "$fork:$f" 2>/dev/null &&
            echo "changes $f (under $TEST_FROZEN, never changed)"
    done
    if [[ -n $TEST_SKIP ]]; then
        git diff -U0 "$c^" "$c" -- "$@" | grep -E '^\+[^+]' | grep -E "$TEST_SKIP" | head -3 | sed 's/^/adds a skip: /'
    fi
    if [[ -n $TEST_COUNT ]]; then
        before=$(test_count "$c^" "$@")
        after=$(test_count "$c" "$@")
        ((after < before)) && echo "the count of tests and assertions falls from $before to $after"
    fi
}

audit_tests() { # audit_tests ID BASE: 0 ok (or nothing to do), 1 a commit was reverted, 2 it could not be; reason on stdout
    local id=$1 spec_tip branch tip fork from c subject problems
    local -a files
    spec_tip=$(get "$id" spec_tip)
    [[ -n $spec_tip ]] || return 0
    branch=$(task_branch "$id")
    tip=$(git rev-parse -q --verify "$branch") || return 0
    fork=$(git merge-base "$(base_branch "$2")" "$tip" 2>/dev/null) || fork=$spec_tip
    from=$(get "$id" audited)
    [[ -n $from ]] && git merge-base --is-ancestor "$from" "$tip" 2>/dev/null || from=$spec_tip
    for c in $(git rev-list --reverse "$from..$tip"); do
        mapfile -t files < <(git diff --name-only --no-renames "$c^" "$c" | grep -E "$TEST_FILES")
        ((${#files[@]})) || continue
        subject=$(git log -1 --format=%s "$c")
        problems=$(audit_commit "$fork" "$c" "${files[@]}")
        if [[ -n $problems ]]; then
            problems=$(tr '\n' ';' <<<"$problems" | sed 's/;$//; s/;/; /g')
            echo "$(date -Is) test audit: ${c:0:7} \"$subject\": $problems" >>"$B/logs/$id-audit.log"
            # Revert needs the branch checked out and clean; otherwise the
            # audit waits (review requires a clean tree anyway).
            if ! tree_clean; then return 0; fi
            [[ $(current_branch) == "$branch" ]] || rgit switch -q "$branch" || return 0
            if rgit revert --no-edit --no-commit "$c" >/dev/null 2>&1; then
                rgit commit -q -m "revert($id): undo ${c:0:7}, which failed the test audit" \
                    -m "This reverts commit $c ($subject). The batch runner audits test changes after the spec: $problems." \
                    -m "Refs: $(task_note "$id")"
                set_state "$id" audited "$(git rev-parse HEAD)"
                echo "$(date -Is) test audit: reverted ${c:0:7} with $(git rev-parse --short HEAD)" >>"$B/logs/$id-audit.log"
                echo "the runner reverted ${c:0:7} (\"$subject\") because it $problems; see the test repair rules"
                return 1
            fi
            rgit revert --abort >/dev/null 2>&1
            echo "commit ${c:0:7} (\"$subject\") failed the test audit ($problems) and cannot be reverted automatically"
            return 2
        fi
        if git diff -U0 "$c^" "$c" -- "${files[@]}" | grep -E '^-[^-]' | grep -qE "$TEST_EXPECT"; then
            {
                echo "### $id ${c:0:7} $subject"
                echo
                echo '```diff'
                git diff -U0 "$c^" "$c" -- "${files[@]}" | grep -E '^(\+\+\+|[-+][^-+])' | grep -E "^\+\+\+|$TEST_EXPECT"
                echo '```'
                echo
            } >>"$B/logs/$id-test-changes.md"
        fi
    done
    set_state "$id" audited "$tip"
    return 0
}

run_task() { # run_task ID BASE → 0 done (any final status), 1 stop the batch
    local id=$1 base=$2 mode=start reason="" result out err rc status note attempts sessions before phase n
    # A crash during a task's first agy session leaves the conversation id
    # only in the gate's file: resume it as well.
    [[ $(get "$id" status) == running && ( -n $(get "$id" session) || -s $B/logs/$id.conversation ) ]] &&
        { mode=resume; reason="the runner restarted"; }
    while :; do
        past_stop && { log "stop time reached; $id stays $(get "$id" status)"; return 1; }
        stop_requested after-step && { log "stop requested (after-step); $id stays $(get "$id" status)"; return 1; }
        wait_network || return 1
        (($(free_gb) >= MIN_FREE_GB)) || { log "disk below ${MIN_FREE_GB} GB; stopping"; return 1; }
        if ! tree_clean && [[ $(current_branch) != "$(task_branch "$id")" ]]; then
            log "working tree dirty on $(current_branch), not $id's branch; stopping the batch"
            return 1
        fi
        attempts=$(get "$id" attempts)
        if ((attempts >= MAX_ATTEMPTS)); then
            finish "$id" failed "gave up after $attempts failed attempts (see .batch/logs/$id-*)"
            return 0
        fi
        sessions=$(($(get "$id" sessions) + 1))
        if ((sessions > MAX_SESSIONS)); then
            finish "$id" blocked-owner "more than $MAX_SESSIONS sessions in this phase without finishing (see .batch/logs/$id-*); the step is probably too big for one budget: split it in the task note, then unblock"
            return 0
        fi
        set_state "$id" sessions "$sessions"
        rm -f "$B/out/$id.status"
        set_state "$id" status running
        set_state "$id" started "$(date -Is)"
        before=$(fingerprint "$id")
        guard_before "$id"
        read -r out err rc < <(session "$id" "$base" "$mode" "$reason")

        if result=$(guard_after "$id"); then :; else
            finish "$id" blocked-env "the session changed what the runner protects: $result"
            return 0
        fi
        phase=$(task_phase "$id")

        if [[ -f $B/out/$id.status ]]; then
            status=$(head -1 "$B/out/$id.status" | awk '{print $1}')
            note=$(sed -n '2,$p' "$B/out/$id.status" | tr '\n' ' ' | cut -c1-400)
            if [[ $phase == impl || $phase == repair ]]; then
                result=$(audit_tests "$id" "$base")
                case $? in
                    1)
                        set_state "$id" attempts $((attempts + 1))
                        log "$id: $result (attempt $((attempts + 1)))"
                        mode=resume reason=$result
                        continue
                        ;;
                    2)
                        finish "$id" blocked-owner "$result"
                        return 0
                        ;;
                esac
            fi
            case $status in
                step-done)
                    # One workflow step finished: the next one gets a fresh,
                    # empty session. A "step" that changed nothing is a failed attempt.
                    if [[ $(fingerprint "$id") == "$before" ]]; then
                        set_state "$id" attempts $((attempts + 1))
                        log "$id: session said step-done but changed nothing (attempt $((attempts + 1)))"
                        mode=resume reason="the previous session said step-done but changed nothing"
                    elif [[ $phase == repair ]]; then
                        set_state "$id" phase impl
                        set_state "$id" repair_reason ""
                        set_state "$id" attempts 0
                        set_state "$id" sessions 0
                        log "$id: repair decided${note:+ — $note}; implementation continues on $(task_model "$id")/$(task_effort "$id")"
                        mode=resume reason="a spec-model session decided the test question (TEST REPAIR or TEST UPHELD in the task Log); continue the implementation"
                    else
                        set_state "$id" attempts 0
                        log "$id: step done${note:+ — $note}"
                        mode=resume reason="next step"
                    fi
                    continue
                    ;;
                spec-done)
                    if [[ $phase != spec ]]; then
                        set_state "$id" attempts $((attempts + 1))
                        mode=resume reason="the session wrote spec-done, but $id is not in the spec phase of a split run"
                        log "$id: $reason (attempt $((attempts + 1)))"
                        continue
                    fi
                    if result=$(verify_spec "$id" "$base"); then
                        set_state "$id" phase impl
                        set_state "$id" spec_tip "$(git rev-parse "$(task_branch "$id")")"
                        set_state "$id" audited "$(get "$id" spec_tip)"
                        set_state "$id" attempts 0
                        set_state "$id" sessions 0
                        set_state "$id" session ""
                        set_state "$id" session_agent ""
                        log "$id: spec phase done, spec gate green${note:+ — $note}; implementation phase on $(task_model "$id")/$(task_effort "$id")"
                        if tree_clean && [[ $(current_branch) != main ]]; then rgit switch -q main; fi
                        mode=start reason=""
                        continue
                    fi
                    n=$(($(get "$id" spec_fixes) + 1))
                    set_state "$id" spec_fixes "$n"
                    if ((n > SPEC_RETRIES)); then
                        finish "$id" blocked-owner "the spec gate failed $n times: $result (see .batch/logs/$id-spec-gate.log)"
                        return 0
                    fi
                    log "$id: spec gate failed ($n of $SPEC_RETRIES fixes): $result"
                    mode=resume reason="the runner's spec gate rejected spec-done: $result. The full output is in .batch/logs/$id-spec-gate.log: fix the tests or the models in their own commits and write spec-done again"
                    continue
                    ;;
                repair)
                    if [[ $phase != impl ]]; then
                        set_state "$id" attempts $((attempts + 1))
                        mode=resume reason="the session wrote repair, which only the impl phase of a split run may write: repair a wrong test yourself in a test($id) commit, as AGENTS.md allows"
                        log "$id: $reason (attempt $((attempts + 1)))"
                        continue
                    fi
                    n=$(($(get "$id" repairs) + 1))
                    set_state "$id" repairs "$n"
                    if ((n > REPAIR_RETRIES)); then
                        finish "$id" blocked-owner "the implementation disagreed with the tests $n times; last: $note"
                        return 0
                    fi
                    set_state "$id" phase repair
                    set_state "$id" repair_reason "$note"
                    set_state "$id" attempts 0
                    set_state "$id" sessions 0
                    log "$id: repair requested ($n of $REPAIR_RETRIES) — $note; a spec-model session decides"
                    mode=start reason=""
                    continue
                    ;;
                review)
                    if result=$(verify_review "$id" "$base"); then
                        if ! evaluates "$id"; then
                            finish "$id" review "$note"
                            return 0
                        fi
                        result=$(evaluate "$id" "$base")
                        case $? in
                            0) finish "$id" review "$note" ;;
                            2) finish "$id" review "NOT EVALUATED ($result) — $note" ;;
                            1)
                                n=$(($(get "$id" evals) + 1))
                                set_state "$id" evals "$n"
                                if ((n <= EVAL_ROUNDS)); then
                                    log "$id: the evaluator sent it back ($n of $EVAL_ROUNDS): $result"
                                    mode=resume reason="all gates are green, but an independent evaluator found: $result. Read that file, reproduce each blocker with its command, fix it with a test that fails first, and write review again. If a finding is wrong, prove it in a Log line that starts with EVAL REBUTTAL: and change nothing for it"
                                    continue
                                fi
                                finish "$id" review "CONTESTED by the evaluator: $result — $note"
                                ;;
                        esac
                        return 0
                    fi
                    set_state "$id" attempts $((attempts + 1))
                    log "$id: session said review, but $result (attempt $((attempts + 1)))"
                    mode=resume reason="the session said review, but $result"
                    continue
                    ;;
                blocked-owner | blocked-env)
                    finish "$id" "$status" "$note"
                    return 0
                    ;;
                blocked)
                    finish "$id" blocked-owner "$note"
                    return 0
                    ;;
                *)
                    set_state "$id" attempts $((attempts + 1))
                    mode=resume reason="unknown status '$status' in .batch/out/$id.status; the first line must be one of review, step-done, spec-done, repair, blocked-owner, blocked-env"
                    log "$id: $reason (attempt $((attempts + 1)))"
                    continue
                    ;;
            esac
        fi

        # The session hit its spending cap (checked before the usage-limit
        # test: "budget_exhausted" would match its pattern). Not a usage
        # limit: a fresh session continues from git, if this one got anywhere.
        if jq -e '.subtype == "error_max_budget_usd"' "$out" >/dev/null 2>&1; then
            if [[ $(fingerprint "$id") == "$before" ]]; then
                set_state "$id" attempts $((attempts + 1))
                log "$id: session budget \$$SESSION_BUDGET reached with no progress (attempt $((attempts + 1)))"
            else
                set_state "$id" attempts 0
                log "$id: session budget \$$SESSION_BUDGET reached; a fresh session continues from git"
            fi
            mode=resume reason="the previous session reached its budget"
            continue
        fi
        if no_session "$out" "$err"; then
            log "$id: session not found; starting a new one from the repository state"
            mode=start
            continue
        fi
        if { ended_in_error "$rc" "$out" && network_error "$out" "$err"; } || ! network_ok; then
            wait_network || return 1
            mode=resume reason="network loss"
            continue
        fi
        # A usage limit, recognised by its message or not: the probe fails
        # while it lasts. Wait until it is restored; not a failed attempt.
        if ended_in_error "$rc" "$out" && { rate_limited "$out" "$err" || ! service_ok "$id"; }; then
            set_state "$id" limit_waits $(($(get "$id" limit_waits) + 1))
            wait_until_available "$id" "$out" "$err" || return 1
            mode=resume reason="usage limit"
            continue
        fi
        set_state "$id" attempts $((attempts + 1))
        if ((rc == 124 || rc == 137)); then
            reason="the attempt timed out after ${TASK_TIMEOUT}s"
        else
            reason="the session ended (exit $rc) without writing the status file"
        fi
        log "$id: $reason"
        mode=resume
    done
}

skip_reason() { # skip_reason ID BASE: why ID cannot run now, if a queued
    # dependency or the task it branches from (`after:<ID>`) did not finish
    local dep st after=""
    [[ ${2:-} == after:* ]] && after=${2#after:}
    for dep in $(task_deps "$1") $after; do
        in_queue "$dep" || continue
        st=$(get "$dep" status)
        case $st in
            review | done) ;;
            blocked | blocked-owner | blocked-env | failed | skipped) echo "dependency $dep is $st"; return 0 ;;
            *) echo "dependency $dep is still $st (queue order?)"; return 0 ;;
        esac
    done
    return 1
}

notify_batch_finished() {
    local id base st ok=0 bad=0 skip=0 body extra=""
    while read -r id base; do
        st=$(get "$id" status)
        case $st in
            review | done) ok=$((ok + 1)) ;;
            skipped) skip=$((skip + 1)) ;;
            *) bad=$((bad + 1)) ;;
        esac
    done < <(queue)
    ((skip > 0)) && extra=", $skip pulada(s)"
    if ((bad > 0)); then
        body="$ok pronta(s), $bad travada(s)/falha(s)$extra. Consulte .batch/report.md."
        notify critical "Batch finalizado com pendências" "$body"
    else
        body="$ok pronta(s)$extra. Pronto para integração."
        notify critical "Batch finalizado" "$body"
    fi
}

cmd_run() {
    mkdir -p "$B"
    if [[ -z ${BATCH_SCOPED:-} && ${BATCH_MEMORY_MAX:-off} != off ]] && command -v systemd-run >/dev/null; then
        export BATCH_SCOPED=1
        exec systemd-run --user --scope --quiet --unit="draw-batch-$$" \
            -p MemoryHigh="${BATCH_MEMORY_HIGH:-infinity}" -p MemoryMax="$BATCH_MEMORY_MAX" \
            -p MemorySwapMax=0 bash "$0" run
    fi
    if [[ -z ${BATCH_INHIBITED:-} ]] && command -v systemd-inhibit >/dev/null; then
        export BATCH_INHIBITED=1
        exec systemd-inhibit --what=sleep:idle:handle-lid-switch --who=batch-tasks \
            --why="unattended task batch" bash "$0" run
    fi
    exec 9>"$B/lock"
    BATCH_RUNNING_CMD=1
    flock -n 9 || die "another runner holds $B/lock"
    cmd_check >"$B/check.log" 2>&1 || die "pre-flight check failed (see $B/check.log)"
    # Every ref, outside the sessions' reach (.batch/ is read-only in the
    # sandbox): the last line of defence if .git itself is damaged.
    git bundle create "$B/backup.bundle" --all >/dev/null 2>&1 || log "warning: could not write $B/backup.bundle"
    rm -f "$B/stop"
    log "batch started (pid $$)"
    local id base why mode last_msg
    while read -r id base; do
        is_final "$(get "$id" status)" && continue
        if stop_requested; then
            mode=$(stop_mode)
            log "stop requested ($mode); stopping before $id"
            rm -f "$B/stop"
            cmd_report >/dev/null
            notify normal "Batch pausado" "Parada solicitada ($mode) executada."
            exit 0
        fi
        if why=$(skip_reason "$id" "$base"); then
            finish "$id" skipped "$why"
            continue
        fi
        if ! run_task "$id" "$base"; then
            if stop_requested; then
                mode=$(stop_mode)
                rm -f "$B/stop"
                log "batch stopped as requested"
                cmd_report >/dev/null
                notify normal "Batch pausado" "Parada solicitada ($mode) executada."
                exit 0
            fi
            log "batch stopped"
            cmd_report >/dev/null
            last_msg=$(grep -v 'batch stopped$' "$B/runner.log" 2>/dev/null | tail -1 | cut -d' ' -f2-)
            notify critical "Batch parou" "${last_msg:-Consulte .batch/runner.log}"
            exit 1
        fi
        if tree_clean && [[ $(current_branch) != main ]]; then rgit switch -q main; fi
    done < <(queue)
    rm -f "$B/stop"
    log "batch finished"
    cmd_report
    notify_batch_finished
}

# --- status, report, reset -------------------------------------------------------

cmd_status() {
    local id base
    printf '%-5s %-17s %-8s %s\n' TASK STATUS ATTEMPTS NOTE
    while read -r id base; do
        printf '%-5s %-17s %-8s %s\n' "$id" "$(get "$id" status)$(task_split "$id" && echo "/$(task_phase "$id")")" "$(get "$id" attempts)" "$(get "$id" note | cut -c1-100)"
    done < <(queue)
    [[ -f $B/lock ]] && flock -n "$B/lock" true 2>/dev/null || echo "(a runner is active)"
    if stop_requested; then
        printf 'stop requested: %s\n' "$(stop_mode)"
    fi
}

cmd_stop() { # stop [--after-task|--after-step|--clear]: request a graceful stop
    mkdir -p "$B"
    case ${1:---after-task} in
        --after-task | after-task)
            printf 'after-task\n' >"$B/stop"
            log "stop requested: will stop after the current task finishes"
            ;;
        --after-step | after-step)
            printf 'after-step\n' >"$B/stop"
            log "stop requested: will stop after the current step finishes"
            ;;
        --clear | clear)
            rm -f "$B/stop"
            log "stop request cleared"
            ;;
        *) die "usage: batch.sh stop [--after-task|--after-step|--clear]" ;;
    esac
}

cmd_report() {
    local id base branch from v report="$B/report.md" changes=0
    {
        echo "# Batch report — $(date -Is)"
        echo
        while read -r id base; do
            branch=$(task_branch "$id")
            from=$(base_branch "$base")
            echo "## $id — $(get "$id" status)"
            echo
            echo "- branch: \`$branch\` (base \`$from\`), attempts: $(get "$id" attempts), sessions in this phase: $(get "$id" sessions), usage-limit waits: $(get "$id" limit_waits)"
            echo "- model: $(task_models "$id")$(task_split "$id" && echo ", phase: $(task_phase "$id"), spec gate fixes: $(get "$id" spec_fixes), repair rounds: $(get "$id" repairs)")"
            [[ -n $(get "$id" note) ]] && echo "- note: $(get "$id" note)"
            if [[ -s $B/logs/$id-guard.log ]]; then
                echo "- runner guard (refs and files restored or kept):"
                sed 's/^/  - /' "$B/logs/$id-guard.log"
            fi
            if [[ -s $B/logs/$id-audit.log ]]; then
                echo "- test audit:"
                sed 's/^/  - /' "$B/logs/$id-audit.log"
            fi
            for v in "$B/logs/$id"-verdict-[0-9]*.json; do
                [[ -s $v ]] && jq -r --arg f "${v##*/}" '"- evaluation \($f): \(.verdict), \([.criteria[] | select(.result == "pass")] | length)/\(.criteria | length) criteria" + ([.findings[]? | "\n  - [\(.severity)] \(.claim)"] | join(""))' "$v"
            done
            [[ -s $B/logs/$id-test-changes.md ]] && changes=1
            echo "- logs: \`.batch/logs/$id-*\`"
            if git rev-parse --verify -q "$branch" >/dev/null; then
                echo
                echo '```'
                git log --oneline "$from..$branch" 2>/dev/null
                echo '```'
            fi
            echo
        done < <(queue)
        if ((changes)); then
            echo "## Test changes to review"
            echo
            echo "Expectations changed after the spec (TEST REPAIR commits that passed the audit). Check each against the task's ACs."
            echo
            while read -r id base; do
                [[ -s $B/logs/$id-test-changes.md ]] && cat "$B/logs/$id-test-changes.md"
            done < <(queue)
        fi
        echo "## Runner log (last 30 lines)"
        echo
        echo '```'
        tail -30 "$B/runner.log" 2>/dev/null
        echo '```'
    } >"$report"
    cat "$report"
}

cmd_cost() { # what each task's sessions cost, from the logs: spot a runaway before the limit goes
    local id base f n tot; local LC_NUMERIC=C
    printf '%-5s %8s %8s %12s\n' TASK SESSIONS USD 'MAX_CACHE_READ'
    while read -r id base; do
        n=0 tot=0
        for f in "$B/logs/$id"-[0-9]*.json "$B/logs/$id"-eval-[0-9]*.json; do
            [[ -s $f ]] || continue
            n=$((n + 1))
            tot=$(jq -r --argjson t "$tot" '$t + (.total_cost_usd // 0)' "$f" 2>/dev/null || echo "$tot")
        done
        printf '%-5s %8s %8.2f %12s\n' "$id" "$n" "$tot" \
            "$(for f in "$B/logs/$id"-[0-9]*.json; do [[ -s $f ]] && jq -r '.usage.cache_read_input_tokens // 0' "$f"; done 2>/dev/null | sort -n | tail -1)"
    done < <(queue)
}

cmd_reset() { # forget everything about a task: it runs from scratch
    [[ -n ${1:-} ]] || die "usage: batch.sh reset <ID>"
    rm -f "$B/state/$1" "$B/out/$1.status"
    log "$1: reset to pending"
}

cmd_unblock() { # run again: a fresh session continues the current phase from git
    [[ -n ${1:-} ]] || die "usage: batch.sh unblock <ID>"
    set_state "$1" status running
    set_state "$1" attempts 0
    set_state "$1" sessions 0
    set_state "$1" spec_fixes 0
    set_state "$1" repairs 0
    set_state "$1" evals 0
    rm -f "$B/out/$1.status"
    log "$1: unblocked; a fresh session continues from git on the next run"
}

# --- the runner runs from a copy of main's skill --------------------------------
# Task branches made before a runner change carry an older batch.sh (and
# no agy gate), and the runner switches branches while it runs. So `run`
# and `check` re-exec from .batch/runner, extracted from `main`. The
# sandbox mounts .batch/ read-only, so no session can change that copy.

RUNNER_DIR="$B/runner"

install_runner() {
    local tmp
    mkdir -p "$B"
    tmp=$(mktemp -d "$B/.runner.XXXX")
    if git archive main .claude/skills/batch-tasks | tar -x -C "$tmp"; then
        rm -rf "$RUNNER_DIR"
        mv "$tmp/.claude/skills/batch-tasks" "$RUNNER_DIR"
        rm -rf "$tmp"
    else
        rm -rf "$tmp"
        return 1
    fi
}

uses_agy() { local id base; while read -r id base; do [[ $(task_agent "$id") == agy ]] && return 0; done < <(queue); return 1; }

install_agy() { # .agents/ (locally ignored): the permission gate and the skills
    local exclude
    mkdir -p .agents
    [[ -e .agents/skills ]] || ln -s ../.claude/skills .agents/skills
    if [[ ! -f .agents/hooks.json ]] || grep -q agy-gate .agents/hooks.json; then
        cat >.agents/hooks.json <<'JSON'
{
  "batch-gate": {
    "PreToolUse": [
      {
        "matcher": "*",
        "hooks": [
          { "type": "command", "command": "python3 ../.batch/runner/agy-gate.py", "timeout": 60 }
        ]
      }
    ]
  }
}
JSON
    fi
    exclude=$(git rev-parse --git-path info/exclude)
    mkdir -p "$(dirname "$exclude")"
    grep -qx '/.agents/' "$exclude" 2>/dev/null || echo '/.agents/' >>"$exclude"
}

if [[ ${1:-} =~ ^(run|check)$ && $(cd "$SKILL_DIR" && pwd -P) != "$(cd "$RUNNER_DIR" 2>/dev/null && pwd -P)" ]]; then
    install_runner || die "cannot extract .claude/skills/batch-tasks from main into $RUNNER_DIR"
    exec bash "$RUNNER_DIR/batch.sh" "$@"
fi
[[ ${1:-} =~ ^(run|check)$ ]] && [[ -f $B/queue ]] && uses_agy && install_agy

case ${1:-} in
    check) cmd_check ;;
    run) cmd_run ;;
    stop) cmd_stop "${2:-}" ;;
    status) cmd_status ;;
    report) cmd_report ;;
    reset) cmd_reset "${2:-}" ;;
    unblock) cmd_unblock "${2:-}" ;;
    cost) cmd_cost ;;
    *) sed -n '2,84p' "$0"; exit 2 ;;
esac
