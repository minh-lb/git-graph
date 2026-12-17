# Terminal UI Specification

Normative interaction contract for [FR-03–FR-10](requirements.md). All screens use terminal cells, not pixel dimensions. English labels; metadata may be Unicode. The application must never perform Git mutations.

## 1. Layout and responsive behavior

```text
git-graph | project | HEAD: main | Scope: HEAD | 500 commits (limited)
Graph       Hash       Subject / refs
*           a81f9c2    Merge feature/auth [HEAD -> main]
|\
| *         b7d21e4    Add login API [feature/auth]
* |         c3a14f8    Update README
|/
*           9d41a7e    Initial commit
--------------------------------------------------------------
Selected: a81f9c2 | Example Developer | 2026-12-17 09:00 +07:00
j/k Move  Enter Details  b Branches  / Search  f Filter  d Diff
r Reload  ? Help  q Quit
```

Mock data only. Header displays repository name, HEAD state, active scope, displayed/loaded count, and limit/shallow notices. Graph viewport scrolls both axes, uses one row per node plus connector rows, and highlights selected node independent of color (marker/inverse attribute). Hash column shows an unambiguous loaded-history prefix (minimum seven characters); full ID in detail. Labels never obscure the graph. Footer shows active controls and status.

At 100+ columns and 24+ rows, use a graph pane with a side detail preview when space allows. At smaller supported sizes use stacked graph and short preview; at <60 columns or <15 rows show a resize notice and quit/interrupt hint, without discarding state. Recalculate layout on resize; retain selected commit and clamp scroll. Handle grapheme width and wide characters; clip only at grapheme boundaries.

## 2. Views

| View | Content and states |
| --- | --- |
| Graph | Header, node/connector rows, labels, selection, preview, status. Loading, empty, filtered-no-match, error, limited and shallow states. |
| Commit detail | Full ID, author/email, timestamps with offsets, ordered parent IDs or explicit boundary, full message, refs. Scroll text; loading/error/retry supported. |
| Branch selector | HEAD, All, exact local/remote branch choices. Current scope marker; type-to-filter list; Enter applies, Esc cancels. Distinguish remote/local labels. |
| Search | Query input, current match number/total, loaded-scope notice. Enter applies, Esc cancels draft; n/N cycle matching nodes. |
| Filter | Author substring, from date, to date in YYYY-MM-DD, Apply and Clear. Empty fields unrestricted. Invalid dates or from>to retain dialog and show validation. |
| Diff explorer | File list with status and old→new path; diff pane with base, selected file, line numbers where available, binary/truncated/empty/error labels. |
| Help | Keymap grouped by current view; version and read-only mode; Esc closes. |

At narrow sizes diff explorer switches between file list and diff using Tab. At wide sizes use left file list and right diff; Tab changes focus. When no file exists, do not launch a diff command. On merge show "Compared with first parent <ID>"; on root show "Compared with empty tree"; on unavailable shallow parent show "Parent unavailable — diff cannot be computed".

## 3. Input contract

| Context | Keys / behavior |
| --- | --- |
| Graph | Up/Down or j/k previous/next selectable node; PageUp/Down by viewport; Home/End first/last; Left/Right horizontal scroll; Enter details; b scope; / search; n/N next/previous; f filters; d diff; r reload; ? help; q quit. |
| Detail | Up/Down or j/k scroll; PageUp/Down; Home/End; d opens diff; Esc or q returns to graph. |
| Diff | Tab/Shift-Tab cycle pane; file pane Up/Down selects; Enter focuses diff; diff pane scroll; r retries current file; Esc or q returns to origin. |
| Branch selector | Up/Down selects list item; printable text filters; Backspace edits; Enter applies; Esc cancels. |
| Search | Printable input, Left/Right, Backspace, Delete, Enter applies; Esc discards draft. |
| Filter | Tab/Shift-Tab focus; text edits focused field; Enter on Apply/Clear; Esc discards draft. |
| Help | Esc or q closes. |
| Any view | Ctrl-C interrupts; resize updates layout; mouse click selects visible node/file or focuses pane, wheel scrolls pane. |

Input text mode consumes printable keys, including q, n and r, as text rather than global shortcuts. Ignore unsupported mouse events. Do not map connector rows to commits. q in branch/search/filter text fields is text; Esc then q quits from graph. Ctrl-C remains global.

## 4. State transitions

```mermaid
stateDiagram-v2
    [*] --> Loading
    Loading --> Graph: history loaded (including empty)
    Loading --> Error: initial load failed
    Error --> Loading: retry
    Graph --> Loading: scope or reload
    Graph --> Detail: Enter
    Detail --> Graph: Esc
    Graph --> Diff: d
    Detail --> Diff: d
    Diff --> Detail: Esc if opened from detail
    Diff --> Graph: Esc if opened from graph
    Graph --> Overlay: b / search / f / ?
    Overlay --> Graph: apply or cancel
    Graph --> [*]: q
```

A reload retains prior graph while pending, marked stale/loading; on failure keep prior snapshot and show retryable error. Scope change is transactional: update committed scope only on successful load; failure preserves previous scope and selection. Initial load error offers r retry and q quit. Ctrl-C exits from any state. Detail/diff requests display loading immediately; stale response is discarded if selection changed.

## 5. Selection, search and filters

Selection is full ObjectId. Initial selection = first selectable commit. After reload or filter, retain selected ID if still selectable; otherwise choose first selectable commit; no match = no selection. Navigation skips connectors and dimmed rows, clamps at ends. Search wraps, operates on loaded selectable commits and highlights without changing graph geometry; query applies only on Enter, empty query clears. Match case folding is Unicode lowercase (no regex or fuzzy matching). A selected match scrolls into view.

Author/date filters combine using AND; author uses case-insensitive substring on name/email; date uses local calendar date of author timestamp. Unmatched commit rows stay in place with dim/explicit non-color marker and are not selectable; graph edges are unchanged. No-match state still displays graph and count; detail/diff disabled. Search counts only filter-matching rows; recompute on filter/scope change. Clear filter restores eligibility; restore prior ID if still available. No claim about commits beyond loaded limit.

Branch selector uses exact qualified refs internally; scope selection clears search/filter criteria and starts with first selectable commit; manual reload retains criteria. No automatic refresh. Empty graph retains b, r, ?, q and Ctrl-C; unavailable operations show a short status rather than panic.

## 6. Display safety and accessibility

Render sanitized text only; strip/escape terminal controls, including OSC, ESC and C0/C1; allow newlines in message/diff as layout boundaries, not arbitrary control sequences. Never rely solely on lane color or selected-row color. ASCII graph mode affects glyphs only; no-color leaves clear symbols, markers and labels. Respect redirected plain output; never run a pager. Test both 60×15 and 120×40 terminals and Unicode/wide-path fixtures.

See [test plan](test-plan.md) for executable acceptance cases. This specification is a target, not a screenshot of an implemented product.
