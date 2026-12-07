// vite.config.ts pageScripts: the page's startup files, built or the dev server's
declare module "virtual:bsr-page-scripts" {
  const scripts: import("../vite.client.ts").PageScripts;
  export default scripts;
}
