# Lightshow visibility

Choose **Graphics → Scene → Lightshow only** to keep a replay's environment and lightshow while hiding notes, bombs, arcs, chains, sabers, headset, hit scores, score HUD and hit sounds. The replay clock and gameplay results keep running. Return to **Gameplay and lightshow** to restore those visuals. The corresponding setting is `lightshowMode: "full-lightshow"` or `"full"`.

Lightshow-only replay visibility keeps fake walls and permanently non-interactable Noodle walls. An off-grid wall can still interact with the player and is hidden. A wall whose object animation or track can restore interaction is hidden too. Wall classes are computed once when loading the level, so rendering does not scan track events for every visible wall on each frame.

Map previews also have Zen wall choices: `none`, `decor`, `all` and `nonInteractable`. `decor` additionally retains walls wholly outside the four lanes; `nonInteractable` uses the stricter lightshow rule. `all` is still available for maps designed around Chroma's Force Zen Mode Walls.

Lighting is separate from object visibility: `environmentEffects` selects `all`, `strobeFilter`, `none` (the game's default/static lightshow) or `off` (no mapped lighting events). `player` uses the setting the player played with, which TournamentAssistant streams ([ta_live.md](ta_live.md)) and TARF recordings carry; without one it is `all`. A map's own request still wins.
