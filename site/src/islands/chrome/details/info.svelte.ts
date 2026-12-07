// The song and player chips' state from what is known: a BeatLeader score, else the replay's header and the map's files.
import { pageMeta } from "../../../app/chrome/info.ts";
import type { ChromeRules } from "../types.ts";
import type {
  Badge,
  CardLine,
  CardsView,
  ChipId,
  InfoServices,
  MapType,
  Player,
  PlayerStat,
  ReplayInfo,
  ScoreData,
  SessionInfo,
  Song,
  StatLine,
  Summary,
} from "./info-types.ts";

export class Info {
  song = $state<Song>({});
  isPreview = $state(false);
  player = $state<Player | null>(null);
  data = $state<ScoreData | null>(null);
  replay = $state<ReplayInfo | null>(null);
  sessionInfo = $state<SessionInfo | null>(null);
  leaderboardId = $state<string | null>(null);
  lb = $state<{
    bpm?: number;
    stats: { crouchWalls?: number; dodgeWalls?: number } | null;
  } | null>(null);
  key = $state<string | null>(null);
  hash = $state("");
  outdated = $state(false);
  difficulty = $state<string | null>(null);
  mode = $state<string | null>(null);
  label = $state<string | null>(null);
  modifierText = $state("");
  avatarFailed = $state(false);
  // a card's content is made once it shows: made on each load step it slows the cold load
  cards = $state<Record<ChipId, boolean>>({
    songChip: false,
    playerChip: false,
  });
  // the overlay mode routes the website's links to the host page (true: routed)
  navigate: ((url: string, event: MouseEvent) => boolean) | null = null;
  // null between replays
  onPlayer: ((player: Player | null) => void) | null = null;

  readonly #view: CardsView | null = $derived.by(() => {
    if (!this.#rules) return null;
    const state = {
      score: this.data,
      player: this.player,
      replay: this.replay,
      session: this.sessionInfo,
      board: this.lb,
      difficulty: this.difficulty,
      mode: this.mode,
      label: this.label,
      modifiers: this.modifierText,
      outdated: this.outdated,
      leaderboardId: this.leaderboardId,
      key: this.key,
      song: this.song,
      isPreview: this.isPreview,
    };
    return JSON.parse(
      this.#rules.info_cards(JSON.stringify(state), location.host),
    );
  });
  readonly shownPlayer: Player | null = $derived(
    this.player || (this.#view ? this.#view.replayPlayer : null),
  );
  readonly difficultyBadge = $derived(
    this.#view ? this.#view.difficultyBadge : "",
  );
  readonly difficultyColor = $derived(
    this.#view ? this.#view.difficultyColor : null,
  );
  readonly playerSub = $derived(this.#view ? this.#view.playerSub : "");

  readonly #services: InfoServices | null;
  readonly #rules: ChromeRules | null;
  #lbLookup: string | null = null;
  #lbFor: string | null = null;
  #blobUrl: string | null = null;
  #mediaKey = "";
  readonly chips: Record<ChipId, HTMLElement | null> = {
    songChip: null,
    playerChip: null,
  };

  constructor(
    services: InfoServices | null = null,
    rules: ChromeRules | null = null,
  ) {
    this.#services = services;
    this.#rules = rules;
  }

  #use(): InfoServices {
    if (!this.#services) throw new Error("the chips fetch in the browser only");
    return this.#services;
  }

  reset(): void {
    this.song = {};
    this.isPreview = false;
    this.player = null;
    this.data = null;
    this.replay = null;
    this.sessionInfo = null;
    this.leaderboardId = null;
    this.#lbLookup = null;
    this.lb = null;
    this.#lbFor = null;
    this.key = null;
    this.hash = "";
    this.outdated = false;
    this.difficulty = null;
    this.mode = null;
    this.label = null;
    this.modifierText = "";
    this.avatarFailed = false;
    this.cards = { songChip: false, playerChip: false };
    if (this.#blobUrl) URL.revokeObjectURL(this.#blobUrl);
    this.#blobUrl = null;
    if (this.onPlayer) this.onPlayer(null);
  }

  showCard(id: ChipId): void {
    if (id === "songChip") this.#fetchLeaderboard();
    this.cards[id] = true;
  }

  // The song BPM and the dodge / crouch wall counts, which the score does not carry, the first time the map card shows.
  #fetchLeaderboard() {
    const id = this.leaderboardId;
    // a preview's card shows the map's own BPM and no score statistics
    if (!id || this.#lbFor === id || this.isPreview) return;
    this.#lbFor = id;
    const { net, apiUrl } = this.#use();
    fetch(
      net(`${apiUrl()}/leaderboard/${encodeURIComponent(id)}?page=1&count=1`),
    )
      .then((response) => (response.ok ? response.json() : null))
      .then((answer) => {
        if (!answer || this.leaderboardId !== id) return;
        const difficulty = answer.difficulty || {};
        this.lb = {
          bpm: answer.song && answer.song.bpm,
          stats: difficulty.difficultyStatistics || null,
        };
      })
      .catch(() => {});
  }

  #songChanged() {
    const chip = this.chips.songChip;
    if (
      this.cards.songChip &&
      chip &&
      chip.matches(":hover, .open, :focus-within")
    )
      this.#fetchLeaderboard();
  }

  score(data: ScoreData): void {
    this.data = data;
    this.leaderboardId = data.leaderboardId;
    this.setSong({
      name: data.song.name,
      subName: data.song.subName,
      author: data.song.author,
      mapper: data.song.mapper,
      cover: data.song.cover,
      hash: data.song.hash,
    });
    this.modifierText = data.modifiers || "";
    this.setPlayer(data.player);
  }

  // The BSOR header: the player by id unless a score gave it; the BeatSaver key always (a score gives none), its cover
  // and mapper unless a score gave them.
  replayInfo(info: ReplayInfo): void {
    this.replay = info;
    if (!this.data) this.modifierText = info.modifiers || "";
    this.hash = this.#rules!.replay_map_hash(info.hash || "");
    const { net, apiUrl } = this.#use();
    if (!this.player && info.playerId) {
      fetch(net(`${apiUrl()}/player/${info.playerId}`))
        .then((response) => (response.ok ? response.json() : null))
        .then((player) => player && !this.player && this.setPlayer(player))
        .catch(() => {});
    }
    if (!this.key && this.hash.length === 40) {
      const hash = this.hash;
      fetch(net(`https://api.beatsaver.com/maps/hash/${hash}`))
        .then((response) => (response.ok ? response.json() : null))
        .then((map) => {
          if (!map || this.hash !== hash) return;
          this.key = map.id;
          const versions: { hash: string; coverURL?: string }[] =
            map.versions || [];
          const version =
            versions.find(
              (candidate) => candidate.hash.toLowerCase() === hash,
            ) || versions[0];
          this.setSong({
            cover: this.song.cover ? undefined : version && version.coverURL,
            mapper:
              this.song.mapper ||
              (map.metadata && map.metadata.levelAuthorName),
          });
        })
        .catch(() => {});
    }
  }

  preview({
    name,
    mapper,
    hash,
  }: {
    name?: string;
    mapper?: string;
    hash?: string;
  }): void {
    this.isPreview = true;
    this.setSong({ name: name || undefined, mapper: mapper || undefined });
    if (hash) this.replayInfo({ hash, modifiers: "" });
    this.#previewLeaderboard();
  }

  // The map's info.dat: song names unless a score named them.
  session(
    s: SessionInfo,
    mode: string | null,
    difficulty: string | null,
  ): void {
    this.sessionInfo = s;
    this.mode = mode;
    this.difficulty = difficulty || s.difficulty || null;
    this.label = s.difficultyLabel || null;
    this.setSong({
      name: this.song.name || s.songName,
      subName: this.song.subName || s.songSubName,
      author: this.song.author || s.songAuthor,
      mapper: this.song.mapper || s.mapper,
    });
    this.#previewLeaderboard();
  }

  // A map preview's card links the played difficulty's leaderboard once the hash and the difficulty are known.
  #previewLeaderboard() {
    if (
      !this.isPreview ||
      this.leaderboardId ||
      this.hash.length !== 40 ||
      !this.difficulty ||
      !this.mode
    )
      return;
    const key = `${this.hash}|${this.difficulty}|${this.mode}`;
    if (this.#lbLookup === key) return;
    this.#lbLookup = key;
    this.#use()
      .leaderboardId(this.hash, this.difficulty, this.mode)
      .then((id) => {
        if (!id || this.#lbLookup !== key) return;
        this.leaderboardId = id;
        this.#songChanged();
      })
      .catch(() => {});
  }

  mapCover(bytes: Uint8Array | null | undefined): void {
    if (this.song.cover || !bytes || !bytes.length) return;
    const png = bytes[0] === 0x89 && bytes[1] === 0x50;
    this.#blobUrl = URL.createObjectURL(
      new Blob([bytes as Uint8Array<ArrayBuffer>], {
        type: png ? "image/png" : "image/jpeg",
      }),
    );
    this.setSong({ cover: this.#blobUrl });
  }

  // A BeatSaver zip whose URL lacks the replay's hash is another map version.
  mapSource(zipUrl: string | null): void {
    this.outdated = this.#rules!.map_outdated(zipUrl ?? undefined, this.hash);
  }

  setSong(song: Song): void {
    const next = { ...this.song };
    for (const [k, v] of Object.entries(song) as [
      keyof Song,
      string | undefined,
    ][])
      if (v !== undefined && v !== null && v !== "") next[k] = v;
    this.song = next;
    this.#updateTitle();
    this.#songChanged();
  }

  setPlayer(p: Player): void {
    if (p.avatar !== this.player?.avatar) this.avatarFailed = false;
    this.player = p;
    this.#updateTitle();
    if (this.onPlayer) this.onPlayer(p);
  }

  songLink(): { href: string; site: boolean } | null {
    return this.#view ? this.#view.songLink : null;
  }

  get leaderboardUrl(): string | null {
    return this.#view ? this.#view.leaderboardUrl : null;
  }

  get beatsaverUrl(): string | null {
    return this.#view ? this.#view.beatsaverUrl : null;
  }

  playerLink(): string | null {
    return this.#view ? this.#view.playerLink : null;
  }

  songBadges(): Badge[] {
    return this.#view ? this.#view.songBadges : [];
  }

  mapTypes(): MapType[] {
    return this.#view ? this.#view.mapTypes : [];
  }

  mapStats(): StatLine[] {
    return this.#view ? this.#view.mapStats : [];
  }

  playerBadges(): Badge[] {
    return this.#view ? this.#view.playerBadges : [];
  }

  playerRanks(): string[] {
    return this.#view ? this.#view.playerRanks : [];
  }

  playerStats(): PlayerStat[] {
    return this.#view ? this.#view.playerStats : [];
  }

  playerLines(): CardLine[] {
    const lines = this.#view ? this.#view.playerLines : [];
    return lines.map((line) =>
      line.date === undefined
        ? line
        : {
            text: line.text,
            bold: new Date(line.date).toLocaleDateString(undefined, {
              year: "numeric",
              month: "short",
              day: "numeric",
            }),
          },
    );
  }

  cardClick(e: MouseEvent): void {
    const link = (e.target as Element).closest<HTMLAnchorElement>(
      "a[data-site]",
    );
    if (link && this.navigate && this.navigate(link.href, e))
      e.preventDefault();
  }

  summary(): Summary {
    const player = this.player;
    const song = this.song;
    return {
      song: song.name
        ? {
            name: song.name,
            subName: song.subName || "",
            author: song.author || "",
            mapper: song.mapper || "",
            cover:
              song.cover && !song.cover.startsWith("blob:") ? song.cover : "",
            hash: song.hash || this.hash || "",
          }
        : null,
      player: player
        ? {
            id: player.id,
            name: player.name,
            avatar: player.avatar || "",
            country: player.country || "",
          }
        : null,
      difficulty: this.difficulty || null,
      mode: this.mode || null,
      leaderboardId: this.leaderboardId || null,
      accuracy: this.data ? this.data.accuracy : null,
      pp: this.data ? this.data.pp : null,
    };
  }

  #updateTitle() {
    const song = this.song;
    const meta = this.#view && this.#view.title;
    if (!song.name || !meta) return;
    pageMeta(meta.title, meta.description);
    if (!window.MediaMetadata || !navigator.mediaSession) return;
    const key = [
      song.name,
      song.subName,
      song.author,
      meta.album,
      song.cover,
      this.isPreview,
    ].join("\n");
    if (key === this.#mediaKey) return;
    this.#mediaKey = key;
    navigator.mediaSession.metadata = new MediaMetadata({
      title: song.name,
      artist: meta.artist,
      album: meta.album,
      artwork: song.cover ? [{ src: song.cover }] : [],
    });
  }
}
