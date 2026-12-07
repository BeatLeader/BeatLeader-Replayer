// The start page's trending lists' rules: crates/bsr-shell-library's leaderboard (the engine package).
import type { TrendingRules } from "../../islands/start/trending.ts";
import {
  compact_count,
  difficulties_text,
  trending_accuracy,
  trending_items,
  trending_url,
} from "../pkg/bsr_web.js";

export const trendingRules: TrendingRules = {
  url: (name, apiUrl) =>
    trending_url(name, apiUrl, Math.floor(Date.now() / 1000)),
  items: (name, reply) => {
    const items = trending_items(name, reply);
    return items === undefined ? null : JSON.parse(items);
  },
  compact: (value) => compact_count(Number(value)),
  accuracy: (accuracy) => trending_accuracy(accuracy ?? 0),
  difficulties: (count) => difficulties_text(count),
};
