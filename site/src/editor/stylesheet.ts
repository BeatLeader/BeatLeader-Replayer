let linked: Promise<void> | null = null;

function link(href: string): Promise<void> {
  return new Promise((resolve) => {
    const link = document.createElement("link");
    link.rel = "stylesheet";
    link.href = href;
    link.onload = link.onerror = () => resolve();
    document.head.append(link);
  });
}

// before the editor's first draw: the timeline reads its colors at mount
export function linkStylesheet(): Promise<void> {
  return (linked ??= Promise.all([
    link(new URL("./editor.css", import.meta.url).href),
    link(new URL("./panels.css", import.meta.url).href),
  ]).then(() => {}));
}
