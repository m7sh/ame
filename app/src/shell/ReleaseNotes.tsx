import type { ReactNode } from 'react';
import { desktop } from '@/desktop';

/**
 * A GitHub release body, the update popup's "What's new": the Markdown a
 * changelog uses (headings, bullet lists, bold, code, links), rendered as
 * React elements. Anything else is plain text, and raw HTML is never
 * rendered; HTML comments (GitHub's release templates) are dropped.
 */
export function ReleaseNotes({ markdown }: { markdown: string }) {
  return <div className="flex flex-col gap-2 type-callout text-primary">{blocks(markdown)}</div>;
}

type Block = { kind: 'heading'; text: string } | { kind: 'list'; items: string[] } | { kind: 'paragraph'; text: string };

export function parseBlocks(markdown: string): Block[] {
  const lines = markdown.replace(/<!--[\s\S]*?-->/g, '').replace(/\r\n?/g, '\n').split('\n');
  const result: Block[] = [];
  let paragraph: string[] = [];
  let list: string[] | null = null;

  const flush = () => {
    if (paragraph.length) result.push({ kind: 'paragraph', text: paragraph.join(' ') });
    paragraph = [];
    if (list) result.push({ kind: 'list', items: list });
    list = null;
  };

  for (const raw of lines) {
    const line = raw.trim();
    const heading = /^#{1,6}\s+(.*)$/.exec(line);
    const bullet = /^[-*+]\s+(.*)$/.exec(line);
    if (!line) {
      flush();
    } else if (heading) {
      flush();
      result.push({ kind: 'heading', text: heading[1]!.replace(/\s+#+$/, '') });
    } else if (bullet) {
      if (paragraph.length) {
        result.push({ kind: 'paragraph', text: paragraph.join(' ') });
        paragraph = [];
      }
      (list ??= []).push(bullet[1]!);
    } else if (list) {
      // A wrapped list item.
      list[list.length - 1] += ` ${line}`;
    } else {
      paragraph.push(line);
    }
  }
  flush();
  return result;
}

function blocks(markdown: string): ReactNode[] {
  return parseBlocks(markdown).map((block, i) => {
    switch (block.kind) {
      case 'heading':
        return (
          <h3 key={i} className="mt-1 type-callout-emphasized">
            {inline(block.text)}
          </h3>
        );
      case 'list':
        return (
          <ul key={i} className="flex list-disc flex-col gap-1 ps-5">
            {block.items.map((item, j) => (
              <li key={j}>{inline(item)}</li>
            ))}
          </ul>
        );
      case 'paragraph':
        return <p key={i}>{inline(block.text)}</p>;
    }
  });
}

const INLINE = /(\*\*[^*]+\*\*|__[^_]+__|`[^`]+`|\[[^\]]+\]\([^)\s]+\)|https?:\/\/[^\s)<>]+)/g;

function inline(text: string): ReactNode[] {
  return text.split(INLINE).map((part, i) => {
    if (!part) return null;
    if (/^(\*\*|__)/.test(part) && part.length > 4) return <strong key={i}>{part.slice(2, -2)}</strong>;
    if (part.startsWith('`') && part.length > 2) {
      return (
        <code key={i} className="rounded-[4px] bg-quinary px-1 font-mono text-[0.92em]">
          {part.slice(1, -1)}
        </code>
      );
    }
    const link = /^\[([^\]]+)\]\(([^)\s]+)\)$/.exec(part);
    if (link) return <ExternalLink key={i} href={link[2]!} label={link[1]!} />;
    if (/^https?:\/\//.test(part)) return <ExternalLink key={i} href={part} label={part} />;
    return part;
  });
}

function ExternalLink({ href, label }: { href: string; label: string }) {
  if (!/^https?:\/\//i.test(href)) return <>{label}</>;
  return (
    <a
      href={href}
      target="_blank"
      rel="noreferrer"
      className="break-words text-key hover:underline"
      onClick={(e) => {
        if (!desktop?.openExternal) return;
        e.preventDefault();
        desktop.openExternal(href);
      }}
    >
      {label}
    </a>
  );
}
