/**
 * Compare doc comments in yuzuko.d.ts with @types/web.
 *
 * A shared declaration keeps the reference description, its `@deprecated` tags,
 * and its MDN link. Further paragraphs and caller-facing tags are allowed.
 * An MDN URL may name the same member on another interface. Comments are for
 * people writing programs on this runtime: a comment that names the host
 * implementation is a finding even when the declaration is Yuzuko-only.
 *
 * Parsing uses the TypeScript 7 IPC client, as in compare.mjs.
 */
import { API, DiagnosticCategory } from "typescript/sync";
import { createFileSystem } from "typescript/fs";
import * as ts from "typescript/ast";

let api;

function compiler() {
  if (!api) {
    api = new API();
    process.once("exit", () => {
      try {
        api?.[Symbol.dispose]();
      } catch {
        // The compiler process has already exited.
      }
    });
  }
  return api;
}

const DEVELOPER_TERMS = [
  { re: /\bwgpu\b/i, term: "wgpu" },
  { re: /\bwinit\b/i, term: "winit" },
  { re: /\bvello(?:_gpu|_cpu)?\b/i, term: "vello" },
  { re: /\bpristine\b/i, term: "pristine" },
  { re: /\bgetaddrinfo\b/, term: "getaddrinfo" },
  { re: /\bcppgc\b/i, term: "cppgc" },
  { re: /Symbol\.hasInstance/, term: "Symbol.hasInstance" },
  { re: /@internal\b/, term: "@internal" },
  { re: /environment lock/, term: "environment lock" },
  { re: /\brusty_/, term: "rusty_" },
  { re: /\brav1d\b/, term: "rav1d" },
  { re: /host lookup/, term: "host lookup" },
];

/**
 * @param {string} yuzukoText
 * @param {string} webText
 */
export function compareComments(yuzukoText, webText) {
  const yuzuko = open(yuzukoText, "yuzuko.d.ts");
  const web = open(webText, "web.d.ts");
  try {
    const findings = [];
    for (const [path, yList] of yuzuko.entries) {
      const wList = resolve(web, path);
      if (!wList) continue;
      const webDoc = wList.find(Boolean);
      if (!webDoc) continue;
      const yDoc = visible(yList);
      if (!covers(yDoc, webDoc)) {
        findings.push(commentFinding(path, webDoc, yDoc));
      }
      for (let index = 1; index < wList.length; index += 1) {
        const later = wList[index];
        if (!later || sameStandard(later, webDoc)) continue;
        if (parseDoc(later).paragraphs.length === 0) continue;
        if (index >= yList.length) continue;
        const yLater = yList[index] ?? yDoc;
        if (!covers(yLater, later)) {
          findings.push(
            commentFinding(`${path} overload ${index + 1}`, later, yLater),
          );
        }
      }
    }
    findings.push(...developerFindings(yuzukoText));
    findings.sort((a, b) => (a.path < b.path ? -1 : a.path > b.path ? 1 : 0));
    return { findings };
  } finally {
    yuzuko.release();
    web.release();
  }
}

/**
 * Rewrite shared comments so they start with the reference text.
 * Yuzuko paragraphs that are not a paraphrase of that text stay after it.
 *
 * @param {string} yuzukoText
 * @param {string} webText
 */
export function syncComments(yuzukoText, webText) {
  const yuzuko = open(yuzukoText, "yuzuko.d.ts");
  const web = open(webText, "web.d.ts");
  try {
    const edits = [];
    const used = new Set();
    let replaced = 0;
    let inserted = 0;
    for (const place of yuzuko.places) {
      const wList = resolve(web, place.path);
      if (!wList) continue;
      const primary = wList.find(Boolean);
      if (!primary) continue;
      const webDoc = wList[place.index] || primary;
      if (place.index > 0 && !place.doc) {
        if (!wList[place.index] || sameStandard(wList[place.index], primary)) {
          continue;
        }
        if (parseDoc(wList[place.index]).paragraphs.length === 0) continue;
      }
      if (place.doc && covers(place.doc, webDoc)) continue;
      const key = place.commentStart ?? place.lineStart;
      if (used.has(`${key}:${place.path}`)) continue;
      used.add(`${key}:${place.path}`);
      const next = formatMerged(place.doc, webDoc, place.indent, !place.doc);
      if (!next || next === place.doc) continue;
      if (place.doc) {
        edits.push({
          start: place.commentStart,
          end: place.commentEnd,
          text: next,
        });
        replaced += 1;
      } else if (
        yuzukoText.slice(place.lineStart, place.tokenStart).trim() === ""
      ) {
        edits.push({ start: place.lineStart, end: null, text: `${next}\n` });
        inserted += 1;
      } else {
        edits.push({
          start: place.tokenStart,
          end: null,
          text: `\n${next}\n${place.indent}`,
        });
        inserted += 1;
      }
    }
    return { text: applyEdits(yuzukoText, edits), replaced, inserted };
  } finally {
    yuzuko.release();
    web.release();
  }
}

function commentFinding(path, webDoc, yDoc) {
  const web = parseDoc(webDoc);
  const yuzuko = parseDoc(yDoc);
  let note = "The description does not start with the @types/web text.";
  if (web.paragraphs.length === 0 && yuzuko.paragraphs.length === 0) {
    note = "The MDN link or @deprecated tag does not follow @types/web.";
  } else if (
    web.paragraphs.every((paragraph, index) =>
      yuzuko.paragraphs[index] === paragraph
    )
    && web.paragraphs.length <= yuzuko.paragraphs.length
  ) {
    note = "The MDN link or @deprecated tag does not follow @types/web.";
  }
  return {
    path,
    kind: "comment",
    web: clip(webDoc),
    yuzuko: yDoc ? clip(yDoc) : null,
    note,
  };
}

function developerFindings(text) {
  const findings = [];
  const blocks = text.matchAll(/\/\*\*[\s\S]*?\*\//g);
  for (const block of blocks) {
    for (const term of DEVELOPER_TERMS) {
      if (!term.re.test(block[0])) continue;
      const line = text.slice(0, block.index).split("\n").length;
      findings.push({
        path: `yuzuko.d.ts:${line}`,
        kind: "comment",
        web: null,
        yuzuko: clip(block[0]),
        note:
          `Doc comments are for programs on this runtime. Remove \`${term.term}\`.`,
      });
    }
  }
  return findings;
}

function open(text, fileName) {
  const virtualName = `/virtual/${fileName}`;
  const snapshot = compiler().createSnapshot({
    fileSystem: createFileSystem([[virtualName, text]]),
    createPrograms: [{
      rootFiles: [virtualName],
      compilerOptions: { noLib: true },
    }],
  });
  try {
    const program = snapshot.operation.createdPrograms?.[0];
    const source = program?.getSourceFile(virtualName);
    if (!source) {
      throw new Error(`${fileName}: TypeScript did not return a source file`);
    }
    const first = program.getSyntacticDiagnostics(virtualName).find((
      diagnostic,
    ) => diagnostic.category === DiagnosticCategory.Error);
    if (first) {
      const where = source.getLineAndCharacterOfPosition(first.pos ?? 0);
      throw new Error(`${fileName}:${where.line + 1}: ${first.text}`);
    }
    const entries = new Map();
    const heritage = new Map();
    const places = [];
    walkStatements(
      source.statements,
      "",
      source,
      text,
      entries,
      heritage,
      places,
    );
    let released = false;
    return {
      entries,
      heritage,
      places,
      release: () => {
        if (released) return;
        released = true;
        snapshot[Symbol.dispose]();
      },
    };
  } catch (error) {
    snapshot[Symbol.dispose]();
    throw error;
  }
}

function walkStatements(
  statements,
  prefix,
  source,
  text,
  entries,
  heritage,
  places,
) {
  for (const statement of statements ?? []) {
    const kind = ts.SyntaxKind[statement.kind];
    if (
      kind === "InterfaceDeclaration" || kind === "ClassDeclaration"
      || kind === "TypeAliasDeclaration" || kind === "EnumDeclaration"
    ) {
      const name = nodeName(statement, source);
      if (!name) continue;
      const path = qualify("type", prefix, name);
      pushDoc(entries, places, path, statement, source, text);
      if (kind === "InterfaceDeclaration" || kind === "ClassDeclaration") {
        const bases = heritageNames(statement, source);
        const previous = heritage.get(name) ?? [];
        heritage.set(name, [...previous, ...bases]);
      }
      for (const member of statement.members ?? []) {
        const memberNameText = memberName(member, source);
        if (!memberNameText) continue;
        const staticMember = hasModifier(member, ts.SyntaxKind.StaticKeyword);
        const memberPath = staticMember
          ? qualify("value", prefix, `${name}.${memberNameText}`)
          : `${path}.${memberNameText}`;
        pushDoc(entries, places, memberPath, member, source, text);
      }
    } else if (kind === "FunctionDeclaration") {
      const name = nodeName(statement, source);
      if (!name) continue;
      pushDoc(
        entries,
        places,
        qualify("value", prefix, name),
        statement,
        source,
        text,
      );
    } else if (kind === "ModuleDeclaration") {
      const name = nodeName(statement, source);
      if (!name) continue;
      const path = qualify("namespace", prefix, name);
      pushDoc(entries, places, path, statement, source, text);
      const body = statement.body;
      if (body && ts.SyntaxKind[body.kind] === "ModuleBlock") {
        walkStatements(
          body.statements,
          prefix ? `${prefix}.${name}` : name,
          source,
          text,
          entries,
          heritage,
          places,
        );
      }
    } else if (kind === "VariableStatement") {
      for (const decl of statement.declarationList?.declarations ?? []) {
        const name = nodeName(decl, source);
        if (!name) continue;
        pushDoc(
          entries,
          places,
          qualify("value", prefix, name),
          statement,
          source,
          text,
        );
      }
    }
  }
}

function pushDoc(entries, places, path, node, source, text) {
  const list = entries.get(path) ?? [];
  const attached = attachedDoc(node, source, text);
  list.push(attached?.text ?? null);
  entries.set(path, list);
  const tokenStart = node.getStart(source);
  const lineStart = text.lastIndexOf("\n", tokenStart - 1) + 1;
  places.push({
    path,
    index: list.length - 1,
    doc: attached?.text ?? null,
    commentStart: attached?.start ?? null,
    commentEnd: attached?.end ?? null,
    lineStart,
    tokenStart,
    indent: text.slice(lineStart, tokenStart).match(/^[ \t]*/)?.[0] ?? "",
  });
}

function attachedDoc(node, source, text) {
  const start = node.getStart(source);
  const docs = (ts.getJSDocCommentsAndTags(node) ?? []).filter((doc) =>
    ts.SyntaxKind[doc.kind] === "JSDoc"
  );
  let chosen = null;
  for (const doc of docs) {
    const raw = doc.getText(source);
    if (raw.includes("@packageDocumentation")) continue;
    const end = doc.getEnd();
    if (end > start) continue;
    if (!/^\s*$/.test(text.slice(end, start))) continue;
    chosen = { text: raw, start: doc.getStart(source), end };
  }
  return chosen;
}

function heritageNames(node, source) {
  const names = [];
  for (const clause of node.heritageClauses ?? []) {
    for (const type of clause.types ?? []) {
      const name = type.expression?.getText?.(source);
      if (name) names.push(name);
    }
  }
  return names;
}

function memberName(member, source) {
  const kind = ts.SyntaxKind[member.kind];
  if (kind === "ConstructSignature" || kind === "Constructor") return "new";
  if (kind === "CallSignature") return "call";
  if (kind === "IndexSignature" || kind === "SemicolonClassElement") {
    return null;
  }
  if (!member.name) return null;
  return member.name.getText(source);
}

function nodeName(node, source) {
  if (!node?.name || typeof node.name.getText !== "function") return null;
  return node.name.getText(source);
}

function hasModifier(node, kind) {
  return (node.modifiers ?? []).some((modifier) => modifier.kind === kind);
}

function qualify(kind, prefix, name) {
  return prefix ? `${kind}:${prefix}.${name}` : `${kind}:${name}`;
}

function resolve(index, path) {
  const direct = index.entries.get(path);
  if (direct?.some(Boolean)) return direct;
  if (!path.startsWith("type:") || !path.includes(".")) return direct ?? null;
  const body = path.slice("type:".length);
  const dot = body.lastIndexOf(".");
  const owner = body.slice(0, dot);
  const member = body.slice(dot + 1);
  if (owner.includes(".")) return direct ?? null;
  const seen = new Set();
  function walk(name) {
    if (seen.has(name)) return null;
    seen.add(name);
    for (const base of index.heritage.get(name) ?? []) {
      const found = index.entries.get(`type:${base}.${member}`);
      if (found?.some(Boolean)) return found;
      const nested = walk(base);
      if (nested) return nested;
    }
    return null;
  }
  return walk(owner) ?? direct ?? null;
}

function visible(list) {
  let last = null;
  for (const item of list ?? []) if (item) last = item;
  return last;
}

export function parseDoc(text) {
  if (!text) return { paragraphs: [], tags: [], mdn: null };
  const inner = text
    .replace(/^\/\*\*/, "")
    .replace(/\*\/\s*$/, "")
    .split("\n")
    .map((line) => line.replace(/^\s*\* ?/, "").trimEnd())
    .join("\n")
    .trim();
  const paragraphs = [];
  const tags = [];
  let mdn = null;
  let paragraph = [];
  let tag = null;
  const flushParagraph = () => {
    const value = collapse(paragraph.join(" "));
    paragraph = [];
    if (value) paragraphs.push(value);
  };
  const flushTag = () => {
    if (tag) tags.push(collapse(tag));
    tag = null;
  };
  for (const line of inner.split("\n")) {
    const link = line.trim().match(/^\[MDN Reference\]\((https?:\/\/[^)]+)\)/);
    if (link) {
      flushParagraph();
      flushTag();
      mdn = link[1];
      continue;
    }
    if (/^@\w+/.test(line.trim())) {
      flushParagraph();
      flushTag();
      tag = line.trim();
      continue;
    }
    if (line.trim() === "") {
      flushParagraph();
      flushTag();
      continue;
    }
    if (tag) {
      tag += ` ${line.trim()}`;
      continue;
    }
    paragraph.push(line.trim());
  }
  flushParagraph();
  flushTag();
  return { paragraphs, tags, mdn };
}

function collapse(text) {
  return text.replace(/\s+/g, " ").trim();
}

function covers(yText, webText) {
  if (!webText) return true;
  const web = parseDoc(webText);
  const yuzuko = parseDoc(yText);
  if (
    web.paragraphs.some((paragraph, index) =>
      yuzuko.paragraphs[index] !== paragraph
    )
  ) {
    return false;
  }
  if (!mdnOk(yuzuko.mdn, web.mdn)) return false;
  return web.tags.filter((tag) => tag.startsWith("@deprecated")).every((tag) =>
    yuzuko.tags.includes(tag)
  );
}

function sameStandard(left, right) {
  const a = parseDoc(left);
  const b = parseDoc(right);
  return a.paragraphs.join("\n") === b.paragraphs.join("\n")
    && mdnOk(a.mdn, b.mdn);
}

function mdnOk(yuzuko, web) {
  if (!web) return true;
  if (!yuzuko) return false;
  if (yuzuko === web) return true;
  const yuzukoMember = yuzuko.split("/").pop();
  const webMember = web.split("/").pop();
  return Boolean(yuzukoMember) && yuzukoMember === webMember;
}

function standardParagraph(paragraph, webParagraphs) {
  return webParagraphs.some((web) => {
    if (paragraph === web) return true;
    const length = Math.min(paragraph.length, web.length, 60);
    return length >= 40 && paragraph.slice(0, length) === web.slice(0, length);
  });
}

function formatMerged(yText, webText, indent, insert) {
  const web = parseDoc(webText);
  const yuzuko = parseDoc(yText);
  const extras = yuzuko.paragraphs.filter((paragraph) =>
    !standardParagraph(paragraph, web.paragraphs)
  );
  const tags = web.tags.filter((tag) => tag.startsWith("@deprecated"));
  for (const tag of yuzuko.tags) {
    if (!tags.includes(tag)) tags.push(tag);
  }
  const mdn = yuzuko.mdn && mdnOk(yuzuko.mdn, web.mdn)
    ? yuzuko.mdn
    : web.mdn ?? yuzuko.mdn;
  const parts = [];
  for (const paragraph of [...web.paragraphs, ...extras]) parts.push(paragraph);
  let body = parts.join("\n\n");
  if (tags.length > 0) body += `${body ? "\n\n" : ""}${tags.join("\n")}`;
  if (mdn) body += `${body ? "\n\n" : ""}[MDN Reference](${mdn})`;
  if (!body) return null;
  const lines = body.split("\n").flatMap((line) =>
    wrapDocLine(line, indent).map((wrapped) =>
      wrapped ? `${indent} * ${wrapped}` : `${indent} *`
    )
  );
  const open = insert ? `${indent}/**` : "/**";
  return `${open}\n${lines.join("\n")}\n${indent} */`;
}

function wrapDocLine(line, indent) {
  if (!line) return [""];
  const max = Math.max(20, 80 - indent.length - 3);
  const words = line.replaceAll("[MDN Reference]", "[MDN\u0000Reference]")
    .split(/\s+/);
  const out = [];
  let current = "";
  for (const word of words) {
    const next = current ? `${current} ${word}` : word;
    if (next.length > max && current) {
      out.push(current);
      current = word;
    } else {
      current = next;
    }
  }
  if (current) out.push(current);
  return out.map((item) => item.replaceAll("\u0000", " "));
}

function applyEdits(text, edits) {
  const ordered = [...edits].sort((a, b) => b.start - a.start);
  let next = text;
  for (const edit of ordered) {
    if (edit.end == null) {
      next = `${next.slice(0, edit.start)}${edit.text}${
        next.slice(edit.start)
      }`;
    } else {
      next = `${next.slice(0, edit.start)}${edit.text}${next.slice(edit.end)}`;
    }
  }
  return next;
}

function clip(text) {
  const one = collapse(
    text.replace(/^\/\*\*?/, "").replace(/\*\/\s*$/, "").replace(
      /^\s*\*\s?/gm,
      "",
    ),
  );
  return one.length > 240 ? `${one.slice(0, 240)}…` : one;
}
