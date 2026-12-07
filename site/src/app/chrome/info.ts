// The document title and the description meta tags (crates/bsr-shell-library's cards).

export const DEFAULT_TITLE = "Beat Saber web replays";
const DEFAULT_DESCRIPTION =
  "Beat Saber replays and map previews in the browser.";

// No arguments: the start page's. Link previews come from BeatLeader's server, which crawlers get instead of this page.
export function pageMeta(
  title = DEFAULT_TITLE,
  description = DEFAULT_DESCRIPTION,
): void {
  document.title = title;
  const set = (attr: string, key: string, value: string) => {
    let element = document.head.querySelector(`meta[${attr}="${key}"]`);
    if (!element) {
      element = document.createElement("meta");
      element.setAttribute(attr, key);
      document.head.appendChild(element);
    }
    if (element.getAttribute("content") !== value)
      element.setAttribute("content", value);
  };
  set("name", "description", description);
  set("property", "og:title", title);
  set("property", "og:description", description);
  set("name", "twitter:title", title);
  set("name", "twitter:description", description);
}
