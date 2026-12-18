export function matches(commit, refs, query, author, from, through) {
  const contains = (entries, term) => entries.some(text => text.toLowerCase().includes(term));
  const who = [commit.author, commit.email];
  return contains(who, author.trim().toLowerCase())
    && (!from || commit.date >= from)
    && (!through || commit.date <= through)
    && contains([commit.id, commit.subject, ...who, ...refs], query.trim().toLowerCase());
}

export function nextMatch(hits, current, reverse) {
  if (reverse) return hits.findLast(index => index < current) ?? hits.at(-1);
  return hits.find(index => index > current) ?? hits[0];
}

export function graphParts(flags) {
  return {
    up: Boolean(flags & 1), down: Boolean(flags & 2),
    left: Boolean(flags & 4), right: Boolean(flags & 8),
    dot: Boolean(flags & 16), end: Boolean(flags & 32),
    crossing: Boolean(flags & 64),
  };
}

// Different lanes can share an SVG path because each segment starts with its
// own move command. Crossings keep the same gap; markers are painted on top.
export function graphStrokes(cells, height) {
  const edges = new Map(), dots = [];
  const middle = height / 2;
  const radius = Math.min(4, middle);
  const push = (style, segment) => edges.set(style, (edges.get(style) ?? '') + segment);
  cells.forEach((mask, lane) => {
    if (!mask) return;
    const { up, down, left, right, dot, end, crossing } = graphParts(mask);
    const x = lane * 16 + 8;
    const style = 'lane-' + lane % 6;
    // Only a two-way turn can move off-center without breaking a branch
    // junction, disconnecting a marker, or filling an unrelated crossing.
    if (!crossing && !dot && !end && up !== down && left !== right) {
      const dx = left ? -1 : 1;
      const dy = up ? -1 : 1;
      push(style, `M${x} ${up ? 0 : height}V${middle + dy * radius}Q${x} ${middle} ${x + dx * radius} ${middle}H${x + dx * 8}`);
      return;
    }
    if (left || right) {
      const segment = crossing
        ? `M${x - 8} ${middle}H${x - 3}M${x + 3} ${middle}H${x + 8}`
        : `M${left ? x - 8 : x} ${middle}H${right ? x + 8 : x}`;
      push(crossing || mask === 12 ? 'cross' : style, segment);
    }
    if (up || down) push(style, `M${x} ${up ? 0 : middle}V${down ? height : middle}`);
    if (dot || end) dots.push({ style, x, dot });
  });
  return { edges, dots };
}
