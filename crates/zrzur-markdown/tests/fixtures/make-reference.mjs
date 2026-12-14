// Reference: the web client's message pipeline (remark + its plugins, copied
// from packages/client/components/markdown where they are .tsx) printed as
// the same S-expressions as tests/web_reference.rs prints the Rust tree.
//
// Regenerate (needs a web client checkout with node_modules installed):
//   python corpus.py                      # writes inputs.json
//   WEB_CLIENT=path/to/web/packages/client/ node make-reference.mjs inputs.json > web-reference.json
// A random or larger corpus can be checked without committing it:
//   ZRZUR_MD_REFERENCE=out.json cargo test --test web_reference
import { createRequire } from "node:module";
import { pathToFileURL } from "node:url";
import { readFileSync } from "node:fs";

const CLIENT = process.env.WEB_CLIENT ?? "E:/zrzur-work/web-2651/packages/client/";
const MD = CLIENT + "components/markdown/";
const require = createRequire(CLIENT + "package.json");
const imp = (name) => import(pathToFileURL(require.resolve(name)).href);
const impFile = (p) => import(pathToFileURL(p).href);

const { unified } = await imp("unified");
const remarkParse = (await imp("remark-parse")).default;
const remarkBreaks = (await imp("remark-breaks")).default;
const remarkGfm = (await imp("remark-gfm")).default;
const remarkMath = (await imp("remark-math")).default;
const { visit } = await imp("unist-util-visit");
const emojiRegex = (await imp("emoji-regex")).default;
const { sanitise } = await impFile(MD + "sanitise.ts");
const { remarkSubtext, remarkUnderline } = await impFile(MD + "plugins/textMarks.ts");
const LinkifyIt = (await imp("linkify-it")).default;
const linkify = new LinkifyIt({ fuzzyLink: false });
// remarkLinkify.ts, verbatim
const remarkLinkify = () => (tree) => {
  visit(tree, "text", (node, idx, parent) => {
    if (parent.type === "link" || parent.type === "linkReference") return;
    const links = linkify.match(node.value);
    if (links === null) return;
    const newNodes = [
      { type: "text", value: node.value.slice(0, links[0].index) },
      ...links.flatMap((link, idx) => [
        { type: "link", url: link.url, title: link.text, children: [{ type: "text", value: link.text }] },
        { type: "text", value: node.value.slice(link.lastIndex, links[idx + 1]?.index ?? node.value.length) },
      ]),
    ];
    parent.children.splice(idx, 1, ...newNodes);
    return idx + newNodes.length;
  });
};
const { RE_MENTION, mentionTarget } = await impFile(MD + "plugins/mentionTokens.ts");
const { RE_COMMAND_MENTION } = await impFile(MD + "plugins/commandMention.ts");

const RE_CHANNELS = /<#([ABCDEFGHJKMNPQRSTVWXYZ\d]{26})>/g;
const RE_CUSTOM_EMOJI = /:([ABCDEFGHJKMNPQRSTVWXYZ\d]{26}):/g;
const RE_TIMESTAMP = /<t:([0-9]+)(?::(\w))?>/g;
const RIS = "\u{1f1e6}|\u{1f1e7}|\u{1f1e8}|\u{1f1e9}|\u{1f1ea}|\u{1f1eb}|\u{1f1ec}|\u{1f1ed}|\u{1f1ee}|\u{1f1ef}|\u{1f1f0}|\u{1f1f1}|\u{1f1f2}|\u{1f1f3}|\u{1f1f4}|\u{1f1f5}|\u{1f1f6}|\u{1f1f7}|\u{1f1f8}|\u{1f1f9}|\u{1f1fa}|\u{1f1fb}|\u{1f1fc}|\u{1f1fd}|\u{1f1fe}|\u{1f1ff}";
const RE_UNICODE_EMOJI = new RegExp(`([\uE0E0-\uE0E6]?(?:${emojiRegex().source}|(?:\u200C?(?:${RIS}))))`, "g");
const isRI = (s) => new RegExp(`^(?:${RIS})$`).test(s);

function splitter(re, make) {
  return () => (tree) => {
    visit(tree, "text", (node, idx, parent) => {
      const parts = node.value.split(re);
      if (parts.length === 1) return;
      const out = make(parts);
      parent.children.splice(idx, 1, ...out);
      return idx + out.length;
    });
  };
}
const remarkMentions = splitter(RE_MENTION, (els) =>
  els.map((value, i) => (i % 2 ? { type: "mention", mentions: mentionTarget(value) } : { type: "text", value })));
function timestampSeconds(text) {
  if (!/^[0-9]{1,16}$/.test(text)) return undefined;
  const s = Number(text);
  return Number.isSafeInteger(s) && s <= 8_640_000_000_000 / 1000 ? s : undefined;
}
const FORMATS = ["t", "T", "d", "D", "f", "F", "s", "S", "R"];
const remarkTimestamps = splitter(RE_TIMESTAMP, (els) => {
  const out = [{ type: "text", value: els.shift() }];
  for (let i = 0; i < els.length / 3; i++) {
    const sec = timestampSeconds(els[i * 3]);
    const letter = els[i * 3 + 1];
    if (sec === undefined) out.push({ type: "text", value: `<t:${els[i * 3]}${letter ? `:${letter}` : ""}>` });
    else out.push({ type: "timestamp", unix: sec, format: FORMATS.includes(letter ?? "") ? letter : "f" });
    out.push({ type: "text", value: els[i * 3 + 2] });
  }
  return out;
});
const remarkCommandMentions = splitter(RE_COMMAND_MENTION, (els) => {
  const out = [{ type: "text", value: els.shift() }];
  for (let i = 0; i < els.length / 3; i++) {
    out.push({ type: "commandMention", name: els[i * 3], command: els[i * 3 + 1] });
    out.push({ type: "text", value: els[i * 3 + 2] });
  }
  return out;
});
const remarkChannels = splitter(RE_CHANNELS, (els) =>
  els.map((value, i) => (i % 2 ? { type: "channel", id: value } : { type: "text", value })));
function parseUnicodeEmoji(str) {
  const c = str.codePointAt(0);
  const s = c >= 0xe0e0 && c <= 0xe0e6 ? str.substring(1) : str;
  return s.startsWith("\u200C") && isRI(s.substring(1)) ? s.substring(1) : s;
}
const remarkUnicodeEmoji = splitter(RE_UNICODE_EMOJI, (els) => {
  const out = [{ type: "text", value: els.shift() }];
  for (let i = 0; i < els.length / 2; i++) {
    out.push({ type: "unicodeEmoji", str: parseUnicodeEmoji(els[i * 2]) });
    out.push({ type: "text", value: els[i * 2 + 1] });
  }
  return out;
});
const remarkCustomEmoji = splitter(RE_CUSTOM_EMOJI, (els) => {
  const out = [{ type: "text", value: els.shift() }];
  for (let i = 0; i < els.length / 2; i++) {
    out.push({ type: "customEmoji", id: els[i * 2] });
    out.push({ type: "text", value: els[i * 2 + 1] });
  }
  return out;
});
// spoiler.tsx, verbatim
const remarkSpoiler = () => (tree) => {
  const tNodes = tree.children;
  let spillover;
  let spoilerStart = -1;
  let spoilerText;
  visit(tree, "paragraph", (node, tIdx) => {
    for (let i = 0, s, sl; i < node.children.length; ++i) {
      const child = node.children[i];
      if (child.type === "text") {
        const spoilers = child.value.split("||");
        if (spoilers.length === 1) continue;
        node.children.splice(i, 1);
        for (s = 1, sl = spoilers.length; s < sl; ++s) {
          if (spoilerStart !== -1) {
            const sText = spoilers[s - 1],
              elements = node.children.splice(spoilerStart, i - spoilerStart),
              inject = [
                { type: "spoiler", children: [
                  ...(spoilerText ? [{ type: "text", value: spoilerText }] : []),
                  ...(spillover || []),
                  ...elements,
                  ...(sText && (spillover || i !== spoilerStart) ? [{ type: "text", value: spoilers[s - 1] }] : []),
                ] },
                ...(spoilers[s] ? [{ type: "text", value: spoilers[s] }] : []),
              ];
            node.children.splice(spoilerStart, 0, ...inject);
            i = spoilerStart + inject.length - 1;
            spoilerStart = -1;
            spillover = null;
          } else {
            if (spoilers[s - 1]) node.children.splice(i++, 0, { type: "text", value: spoilers[s - 1] });
            spoilerStart = i;
            spoilerText = spoilers[s];
          }
        }
      }
    }
    if (spoilerStart !== -1) {
      if (!spillover) spillover = [];
      spillover.push(...node.children.splice(spoilerStart));
      spoilerStart = 0;
    }
    if (spillover && tIdx === tNodes.length - 1) {
      node.children.push(...(spoilerText ? [{ type: "text", value: spoilerText }] : []), ...spillover);
    }
  });
};

const pipeline = unified()
  .use(remarkParse).use(remarkBreaks).use(remarkGfm)
  .use(remarkMath, { singleDollarTextMath: false })
  .use(remarkUnderline).use(remarkSubtext)
  .use(remarkMentions).use(remarkTimestamps).use(remarkCommandMentions).use(remarkChannels)
  .use(remarkUnicodeEmoji).use(remarkCustomEmoji).use(remarkSpoiler).use(remarkLinkify);

// --- printing, with the hast-level rules (anchors, html as text, <br>) ------
const q = (s) => JSON.stringify(s);
function allowed(href) {
  if (!href) return false;
  try {
    const u = new URL(href);
    return ["http:", "https:", "mailto:", "tel:"].includes(u.protocol);
  } catch { return false; }
}
function inl(nodes) {
  // join text, drop empty text; a link that may not be followed is its text
  const flat = [];
  for (const n of nodes) {
    if (n.type === "link" && !allowed(n.url)) flat.push(...n.children);
    else if (n.type === "image" || n.type === "imageReference") continue;
    else flat.push(n);
  }
  const out = [];
  for (let n of flat) {
    if (n.type === "text" || n.type === "html") {
      const v = n.type === "html" ? n.value.replace(/\r\n|\n|\r/g, " ") : n.value;
      if (!v) continue;
      n = { type: "text", value: v };
      if (typeof out[out.length - 1] === "string") out[out.length - 1] += n.value;
      else out.push(n.value);
    } else out.push(n);
  }
  if (out.length === 1 && out[0] === "\u200B") return "(br)";
  return out.map((n) => (typeof n === "string" ? q(n) : one(n))).join(" ");
}
const wrap = (tag, body) => (body ? `(${tag} ${body})` : `(${tag})`);
let defs = {};
function one(n) {
  switch (n.type) {
    case "strong": return wrap(n.data?.hName === "u" ? "u" : "b", inl(n.children));
    case "emphasis": return wrap("i", inl(n.children));
    case "delete": return wrap("s", inl(n.children));
    case "spoiler": return wrap("spoiler", inl(n.children));
    case "inlineCode": return `(code ${q(n.value)})`;
    case "inlineMath": return `(mathi ${q(n.value)})`;
    case "break": return "(br)";
    case "link": return wrap(`a ${q(n.url)}`, inl(n.children));
    case "linkReference": {
      const d = defs[n.identifier];
      return d && allowed(d) ? wrap(`a ${q(d)}`, inl(n.children)) : inl(n.children);
    }
    case "mention": {
      const m = n.mentions;
      if (m.startsWith("user:")) return `(@user ${m.slice(5)})`;
      if (m.startsWith("role:")) return `(@role ${m.slice(5)})`;
      return m === "everyone" ? "(@everyone)" : "(@here)";
    }
    case "channel": return `(#channel ${n.id})`;
    case "commandMention": return `(/cmd ${q(n.name)} ${n.command})`;
    case "timestamp": return `(t ${n.unix} ${n.format})`;
    case "unicodeEmoji": return `(emoji ${q(n.str)})`;
    case "customEmoji": return `(:emoji ${n.id})`;
    default: return `(?${n.type})`;
  }
}
function blocks(nodes) {
  return nodes.map(block).filter(Boolean).join(" ");
}
function block(n) {
  switch (n.type) {
    case "paragraph":
      return wrap(n.data?.hProperties?.dataSubtext !== undefined ? "sub" : "p", inl(n.children));
    case "heading": return wrap(`h${n.depth}`, inl(n.children));
    case "blockquote": return wrap("quote", blocks(n.children));
    case "list":
      return wrap(n.ordered ? `ol ${n.start ?? 1}` : "ul",
        n.children.map((li) => wrap(li.checked == null ? "li" : `li ${li.checked}`, blocks(li.children))).join(" "));
    case "code": return `(pre ${q(n.lang ?? "")} ${q(n.value)})`;
    case "math": return `(math ${q(n.value)})`;
    case "thematicBreak": return "(hr)";
    case "table":
      return wrap("table", n.children.map((row, r) =>
        wrap("tr", row.children.map((c) => wrap(r ? "td" : "th", inl(c.children))).join(" "))).join(" "));
    case "html": return n.value ? `(p ${q(n.value.replace(/\r\n|\n|\r/g, " "))})` : "";
    case "definition": return "";
    default: return `(?${n.type})`;
  }
}

const inputs = JSON.parse(readFileSync(process.argv[2], "utf8"));
const out = [];
for (const input of inputs) {
  const file = sanitise(input);
  const tree = pipeline.runSync(pipeline.parse(file), file);
  defs = {};
  visit(tree, "definition", (d) => { if (!(d.identifier in defs)) defs[d.identifier] = d.url; });
  out.push([input, blocks(tree.children)]);
}
console.log(JSON.stringify(out, null, 1));
