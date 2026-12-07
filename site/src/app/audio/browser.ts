import { SongBrowser } from "../pkg/bsr_web.js";
const UA = navigator.userAgent.toLowerCase();
export const IS_SAFARI =
  UA.indexOf("safari") !== -1 && UA.indexOf("chrome") === -1;
export const IS_FIREFOX = UA.indexOf("firefox") > -1;
export const BROWSER = IS_SAFARI
  ? SongBrowser.Safari
  : IS_FIREFOX
    ? SongBrowser.Firefox
    : SongBrowser.Other;
