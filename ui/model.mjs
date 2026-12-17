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
