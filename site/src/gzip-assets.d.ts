// vite.client.ts gzipAssets: the gzipped file's URL
declare module "*?gzip" {
  const url: string;
  export default url;
}
