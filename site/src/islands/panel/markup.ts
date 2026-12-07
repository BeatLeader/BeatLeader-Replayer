// Elements the page's scripts write, rendered as markup the island never enters: hydration keeps what they wrote.

const ESCAPES: Record<string, string> = {
  "&": "&amp;",
  "<": "&lt;",
  ">": "&gt;",
  '"': "&quot;",
};

const escape = (text: string) => text.replace(/[&<>"]/g, (c) => ESCAPES[c]);

export function scriptOwned(
  tag: string,
  attributes: Record<string, string | boolean | undefined>,
  text: string,
): string {
  const parts = Object.entries(attributes).flatMap(([name, value]) => {
    if (value === undefined || value === false) return [];
    return [value === true ? name : `${name}="${escape(value)}"`];
  });
  return `<${tag}${parts.map((part) => " " + part).join("")}>${escape(text)}</${tag}>`;
}
