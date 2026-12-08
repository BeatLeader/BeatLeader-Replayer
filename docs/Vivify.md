# Vivify support: research, design, plan

Status 2026-11-11 (Vivify worker 1): research done, a working prototype behind the `vivify` cargo feature (bsr-engine /
bsr-web; bsr-native always), this plan. The round's log is docs/Progress.md "Vivify 1".

Status 2026-11-12 (Vivify worker 2): production split shipped in the tree (section 10): the converter is a second,
lazily loaded wasm module (crates/bsr-vivify-web -> site/src/app/pkg-vivify, run in a Web Worker by site/src/app/vivify.js), it writes a
Vivify pack (bsr_vivify::pack, the same format a stored `<crc>` pack would be), the main module carries only the
renderer and the pack reader; Animators play (default states); remote bundles come from Vivify's repository by CRC
(localhost through the dev proxy; the repository sends no CORS headers). Log: docs/Progress.md "Vivify 2".

Status 2026-11-12 (Vivify worker 3): AssignObjectPrefab (note / bomb / chain / debris prefabs by track, saber prefabs:
pooled instances under the object's transform with its MaterialPropertyBlock, the replaced renderers hidden), passes'
stencil state, prefab directional lights (_LightColor0 / _WorldSpaceLightPos0) and SetRenderingSettings' flat ambient
(SH), and ParticleSystems (the bundle's systems in bsr-particles' tag form, simulated seek-pure from the prefab's
activation, CPU-expanded billboards / meshes drawn with their converted materials). Not done: saber trails' custom
material (the saber's own trail stays), the TrailModule, VideoPlayer, text, Animator transitions. Log:
docs/Progress.md "Vivify 3".

Status 2026-11-12 (Vivify worker 4): the Windows programs are what draws (phase 2 done): bsr-vivify dxbc.rs translates
the Windows bundle's D3D11 programs (DXBC SM4 / SM5) to WGSL in the lazy module's worker, with the constant buffers
named from Unity 2019's subprogram parameters and D3D's conventions fed by the engine (section 13); the Android bundle's
GLSL stands in per program only where a translation fails (none on the five measured maps: the geometry-shader
wireframes fail on both paths) and is decoded only then, so Windows-only maps (43a4b) render. Frame cost: per-draw fill
plans in a shared uniform arena (one upload per chunk), the particle geometry expanded by a compute pass from the
uploaded records, the property events indexed per (target, property) (section 13). An AssignObjectPrefab prefab nothing
of which can draw leaves the standard object visible (logged). Log: docs/Progress.md "Vivify 4".

Status 2026-11-13 (Vivify worker 5, renderer / event side, with Vivify 6 on the converter side): InstantiatePrefab
tracks (Heck's TransformController on the prefab root, AssignTrackParent adoption), GrabPass (named and `_GrabTexture`
screen textures between parts of the main pass), SkinnedMeshRenderers (compute skinning), saber `trailAsset` trails,
geometry programs (emulated in the vertex stage), DXBC `switch` and indexable temps, Noodle's cutout rule for prefab
notes, the MainEffect's alpha for Blits after it, and pipeline / module failures dropped per pipeline instead of
crashing (section 14). Left: cameras and `_CameraDepthTexture`, lights / shadows / reflection probes, Animator
transitions and parameters, humanoid clips, event textures / keywords, tessellation, point-input geometry programs.
Log: docs/Progress.md "Vivify 5".

Status 2026-11-13 (Vivify worker 6, converter / particles / video): a usage survey of the 25 most-played Vivify maps
ranks what is left; crunched textures decode (crunch.rs); TextMeshPro text is baked into meshes and hidden for replays
of Beat Saber 1.42.1+ (the base game's TMP failure, ported); Unity 2021.3 shader parameters (43999); the pack side of
skinned meshes; the Android bundle fetched only when a Windows program fails; particles: late-activated systems play
from their activation, the TrailModule (trails and ribbons), custom vertex streams, and safety limits with an exact
bound of the cap-resolved schedule (4968d's page crash); RenderTexture assets and VideoPlayers (the page plays the
bundle's clip into the RenderTexture; natively the material's default texture stands in). Section 15; log:
docs/Progress.md "Vivify 6".

Status 2026-11-13 (Vivify worker 7, renderer side, with Vivify 8 on the Animator / particles): `_CameraDepthTexture`
(the materials' ShadowCaster passes into the depth pass, an unfilterable bottom-up copy), BeforeMainEffect / AfterMainEffect
Blits with every source and destination, CreateScreenTexture textures (and the frames they captured re-drawn after a
seek), SetMaterialProperty Texture and Keyword (a program per keyword combination), ForwardBase vertex lights
(VERTEXLIGHT_ON; the game's quality level has no pixel lights), the main camera's culling, SetRenderingSettings' sun /
skybox / quality settings parsed, and the page's crash box (the panic's message, Reload, Play on without Vivify). Load:
converted programs that repeat an earlier one's WGSL and reflection are shared, and an instance gets only the
VERTEXLIGHT_ON combinations its lifetime can pick (512ea 166 -> 89 programs, 166 -> 137 pipelines; 44f7c 63 -> 20
pipelines); what is left of the growth is the reachable VERTEXLIGHT_ON programs (Poiyomi's are 50 % larger and compile
slowest) and the casters. Left: prefab cameras and CreateCamera, ForwardAdd / shadows / reflection probes, the
point-input geometry program and tessellation, starting on the first frame's pipelines (Firefox's compile wait).
Section 16; log: docs/Progress.md "Vivify 7".

Status 2026-11-13 (Vivify worker 8, Animator / particles / load, with Vivify 7 on the renderer side): Animator state
machines (parameters, the Any State's and the states' transitions, exit times, cross-fades, speed parameters) planned
once per instance from the map's SetAnimatorProperty events (seek-pure: a binary search per frame); humanoid (muscle)
clips through the bundle's Avatar; Animator-driven ParticleSystem curves (the emission rate as the system's gate);
particles: a pose history for world-space simulation and worldSpace trails of moving nodes, trails of dead particles
(dieWithParticles off), a vertex per minVertexDistance, death sub-emitters, orbital / radial velocity (Local-space
systems), late-activated systems at their own simulationSpeed; the video's LZMA decode resumed where the prefix stopped.
Left: the End/Lines activation rule (512ea: data and Vivify's sync mechanism in section 17, one counter-example),
World-space orbital velocity (section 17), IK goals / twist
distribution / mirroring, collision sub-emitters, mesh-shape emission (4968d), Firefox's pipeline-compile wait (not the
converter: section 17). Section 17; log: docs/Progress.md "Vivify 8".

Status 2026-11-13 (Vivify worker 9, renderer side, with Vivify 10 on video / particles / Animator): the load waits only
for the pipelines its first frame shows in Chrome (the rest compile after it, four at a time, in the order their draws
first show) and for the ones a frame from its time on shows in Firefox (its GPU process runs compiles in turn, holding up
frames); a draw shown before its pipeline exists gets it synchronously in that frame (never drawn without it); natively
pipelines are made at their first frame (`--vivify-prime-all`: at the load). Prefab Cameras render into their
RenderTextures (culling mask, clear flags, perspective / orthographic, depth-only textures as depth; 43a24's photos
re-drawn after a seek from the camera's last active moment); the game's own lighting state read from its GameCore scene
(Flat black ambient, black default reflection): an ambientSkyColor event alone sets the flat ambient, Trilight from the
gradient. Left: CreateCamera (it draws the game's notes), directional shadows (44f7c / 4a2b3 / 4d66f: the game draws
them), reflection probes, 43a5d's LCD / AreaLit content, tessellation and point-input geometry programs. Section 18; log:
docs/Progress.md "Vivify 9".

Status 2026-11-13 (Vivify worker 10, video / particles / Animator, with Vivify 9 on the renderer side): the video plays
in Firefox (its copyExternalImageToTexture refuses video elements: the frames go through ImageBitmaps there, the copy
is made on the GPUQueue so a refusal is a message, not a panic) and both browsers copy only new frames; the End/Lines
"activation rule" is the End clip's animated `simulationSpeed` (a capture with the sync controllers dumped: neither
system is synced), now integrated into the system's clock; particle cost: constant orbits in closed form (43a1f's
182 ms start frame), the noise / orbit tables per particle entry and filled ahead by phase (512ea's 0.1 s noise spikes),
trail points as positions only; Mesh-shaped ShapeModules emit from their mesh (4968d's Arrows). Left: World-space
orbits, collision sub-emitters, Animator force curves (no capture), a GPU path for Firefox's video (importExternalTexture;
wgpu's web backend has none). Section 19; log: docs/Progress.md "Vivify 10".

Status 2026-11-14 (Vivify worker 11, renderer side): 43a1f "You"'s black first notes were an unported realtime
reflection probe (now rendered, six faces in one submission; 43999's custom cubemap bound); Unity's negative-scale
winding (4f82e's ocean stencil), `unity_OcclusionMaskSelector` (44f7c's / 512ea's direct light) and `_HDR` decode values
(43999's nebula); camera / probe keys in the load and a seek hold (512ea's 1.7 s seek frame gone); 43999's end section
16 -> 69 fps in Chrome: geometry programs run as a compute pre-pass (pack VERSION 7; also point input, 43a5d's
Visualizer); 43a5d's LCD screen draws (variant pick). Left: directional shadows, ForwardAdd (43999 before beat 48),
Trilight, CreateCamera, 43a5d's camera textures, tessellation. Section 20; log: docs/Progress.md "Vivify 11, part 2".

Status 2026-11-15 (Vivify worker 12, renderer side): directional shadows drawn (the main light's cascaded shadow map,
the screen-space collect, SHADOWS_SCREEN per receiver; Unity's map size, atlas, bias and fade read from the game's
UnityPlayer.dll; 44f7c's palm shadows); a Vivify map's saber trails win over the viewer's trail styles and
`Player.vivify_controlled()` tells the page what a map controls; ForwardAdd written but gated off (its draws exist and
are lit yet change nothing on 43999: open), Unity's point falloff texture and its Trilight conversion read from the
DLL (the Trilight formulas are in section 21, not applied yet). Left: ForwardAdd's diagnosis, Trilight's edit,
CreateCamera, 43a5d's camera textures, tessellation, the small items. Section 21; log: docs/Progress.md "Vivify 12".

Status 2026-11-15 (Vivify worker 13, renderer side): Unity's exact Trilight projection applied; ForwardAdd on, after the
cause of 43999's black sculpture turned out to be the converter (Unity 2021.2+ parameters: members of common constant
buffers bound only per variant were dropped, so `unity_ObjectToWorld`, `_WorldSpaceLightPos0` and
`unity_OcclusionMaskSelector` were zero in 116 variants of six 43999 shaders); CreateCamera draws the notes its whitelist
culling holds into its colour (through the MainEffect) and depth textures (43999's NotesOne notes, missing before);
prefab cameras' unity_OrthoParams; Blit keys per destination format; idle geometry record buffers released. Left:
CreateCamera's Vivify prefabs and non-whitelist cameras, the environment / game objects in prefab cameras (43a5d),
AreaLit, tessellation, the side views' particle billboards. Section 22; log: docs/Progress.md "Vivify 13".

Status 2026-11-15 (Vivify worker 14, renderer side): tessellation runs as a compute pre-pass with Direct3D 11's
fixed-function tessellator written from Microsoft's D3D11.3 Functional Specification (pack VERSION 10): the hull's
phases, the domain program per corner, then the geometry program; the leading vertex the spec leaves open measured
against the game. 43a4b's and 43a25's grass fields draw blade for blade (43a4b t47 24.31 -> 5.24; 43a25 t62 0.75). The
VertexLit rendering path for prefab cameras (pack VERSION 11: the materials' "Vertex" passes; 43a5d's AreaLit LightMesh
camera draws them now; the AreaLit floor is still black: open). Left: the tessellation records' memory (170 MB on
43a4b's big field) and off-screen cost, AreaLit's light texture, the environment in prefab cameras (43a5d's Droste
sphere), the side views' particle billboards. Section 23; log: docs/Progress.md "Vivify 14".

Status 2026-11-17 (Vivify worker 15, AreaLit / particles / Animator / video): 43a5d's AreaLit floor lights: the
translator adds `ld`'s immediate texel offsets, the converter keeps the values only a VertexLit / ForwardAdd / caster /
variant program reads, and Animator colour curves on [HDR] properties are converted gamma -> linear (the game's dumped
LightMesh texels equal ours). Particles: side views get their own billboard expansion, Mesh-mode systems draw Unity's
built-in meshes (43a25's sky shards), Animator-driven ForceModule values become a force profile (43a4b's dan_p falls);
Firefox's Vivify video is drawn on the GPU from an imported external texture (325 -> 6 ms of main thread per second).
Left: 43a5d's TV-case brightness and game objects in prefab cameras, World collisions (43999), World-space orbital
velocity (512ea, also its intro's curved trails). Section 24; log: docs/Progress.md "Vivify 15".

Status 2026-11-18 (Vivify worker 16, renderer side): prefab cameras whose culling mask holds the game's layers render
the environment and the beatmap objects of those layers with their Vivify draws, without the bloom fog (43a5d's TV
picture shows the map's notes, 43a24's photos the scene); CreateCamera's notes drawn without the bloom fog too; the
tessellation draws keep only the triangles their geometry program emits and draw indirectly (pack VERSION 12: 43a4b
192 -> 93 MB of records); the mirrored draws' pipeline keys are in the load's list (43999's 55.47 s first-use
compiles); bsr-shot draws a video-feedback texture's history (43999's icosphere mosaic). Left: the TV case's alpha
(the OrthoCamera texture's alpha drives AreaLit's light weight; not the mips), 43999's mosaic look (the blocks and the
grain), single-sample camera passes (43a5d's 2048² NoteShadows pass ~150 MB). Section 25; log: docs/Progress.md
"Vivify 16".

Status 2026-11-18 (Vivify worker 17, particles / AudioLink): orbital velocity integrated as UnityPlayer.dll does it
(read from the 1.44.1 DLL: per step the position in the system's current frame turned by Euler angles w h, the
linear step added unturned; steps of frame dt x simulationSpeed split at BS's maximumParticleDeltaTime 0.3), now in
World space too (512ea's intro streaks curve, drop2's purple arcs appear); systems a ParticleSystemForceField acts on
keep their linear path (force fields not ported: drop2's white loops). 43a5d requires the AudioLink mod: its global
`_AudioTexture` stand-in carries AudioLink's theme colours (the light scheme's, dumped from the game), which the TV
picture (WaveBackground's alpha, AreaLit's TV-light weight) and the Droste room read (p9 30.53 -> 24.69). Left: force
fields, World collisions (43999), AudioLink's audio analysis, the TV case's shading, 43a4b's warp streaks, 43a25's
shard orientations, 43a5d's 100 s point cloud. Section 26; log: docs/Progress.md "Vivify 17".

Status 2026-11-18 (Vivify worker 18, particles): ParticleSystemForceFields act as UnityPlayer.dll applies them (read from
the 1.44.1 DLL: the gravity term with its x 30, the four shapes, the gravity focus, the curves at the normalized
distance; pack VERSION 13 carries the fields and the influence lists): 512ea drop2's white loops are drawn (the field's
velocity change between two freezes within 0.2 % of the game's), their trails smooth (a point per table step); a
procedurally prewarmed system moves its prewarm-born particles without the speed modifier (43a4b's warp streaks). Read,
not ported: World collisions and their sub-emitters (43999), the mesh particles' extra rotation flags (43a25: the order
is ZXY as ours). Left: collisions, 43a25's shard look, AudioLink's analysis, the 43a5d items. Section 27; log:
docs/Progress.md "Vivify 18".

Status 2026-11-18 (Vivify worker 19, particles): World collisions and their sub-emitters, as UnityPlayer.dll 1.44.1 does
them (pack VERSION 14 carries the prefabs' colliders and the CollisionModule's planes): a per-frame collision world of
the active colliders (MeshCollider triangles, boxes, spheres) under one BVH, each particle's stepped path swept against
it with PhysX's skin and MTD (a sparkle inside the skin is pushed out on its side of the face), PerformPlaneCollisions'
response (bounce, dampen, lifetime loss, kill speeds), kills ending a particle at its step, Collision sub-emitters born
at the hit in the game's emission frame (the parent's velocity); the Planes type too. 43999's icosphere: StarCrash
sparkles rest on the structure at their radius (the dump's heights / radius 0.96-1.02, ours median 1.0) or fall through
(game 50 % resting, ours 50-60 %). 43a25's shard look is the per-run random seed, not the mesh routine (the dumped
rotations are the game's RNG from the system seed: 30 of 32 particles exact). Left: rateOverDistance emission (read),
the game seed for Vivify systems in pcref renders, the cold seek cost (+13..36 ms on 43999's icosphere). Section 28;
log: docs/Progress.md "Vivify 19".

Status 2026-11-18 (Vivify worker 20, particles): bsr-shot's pcref renders draw the Vivify prefabs' constant-rate particle
systems from the game's random sequence of the capture's freeze dump (each listed particle's block found by its
randomSeed or its draws; comparison-only, the page is unchanged by it: 43a4b's page shots 0 px): 43a25's sky shards
rotate as the game's (32 of 32 within 0.008°, c14 14.63 -> 0.84). On the way, two game rules read from UnityPlayer.dll
and ported for Vivify prefabs (page-visible): a prewarm with sub-emitters lasts their lifetimes longer, and the
NoiseModule's scroll counts only steps with particles while the field is sampled at the stepped position (43999's
butterflies: the dumped velocities to 0.002 u/s, the youngest positions to 0.01 units, the StarCrash events in time and
place); comparisons step the paths at the capture's 165 Hz. Emission over distance read (one accumulator shared with the
rate over time), not ported: no capture shows it (the 512ea arc is the BlackHole system's trails). Left: random rates
(512ea), the 43a5d TV items (the Droste picture's texture). Section 29; log: docs/Progress.md "Vivify 20".

Status 2026-11-18 (Vivify worker 21, 43a5d's TV): Animator curves on a Camera's projection (orthographic size, field of
view, near / far) are carried and applied (pack VERSION 15): 43a5d's two orthographic cameras zoom as in the game, which
fixes both the TV picture's scale and the TV case's brightness (AreaLit's screen light unpremultiplies the texture by
its alpha, and our too-wide view had an alpha-0 frame: 100x light at the screen's edges); c15 t40 32.35 / 55.99 -> 2.01
/ 2.34. GraphicsFormat 28 (R16G16B16A16_SNorm) is drawn as Rgba16Float, clamped to [-1, 1] by the camera's copy.
The 100 s red cloud is TTS_ViewYoinker's Visualizer, a 409 920-point list (MeshTopology.Points) the converter drops;
drawing it works but costs 60.7 MB of geometry records (+69 MB in Chrome): not landed. Firefox's GPU memory grows
~0.5 GB/s on 43a5d at 40 s already in rebuild 21 (Progress.md "Vivify 21": the series, the tools). Left: the Visualizer (records / Firefox), AudioLink's analysis rows (the TV / Droste content), the
OrthoCameraPlayer mips, 512ea's random rates. Section 30; log: docs/Progress.md "Vivify 21".

Status 2026-11-19 (Vivify worker 22, 43a5d's Visualizer and Digital Ambience): point lists are kept (pack VERSION 16),
and a point-input geometry program of at most 4 output vertices runs in the draw's vertex stage instead of the
pre-pass (no records: 16 B instead of 60.7 MB, +0 MB GPU memory in Chrome / Firefox where the records cost +57 / +64
MB, cheaper per frame than the records): 43a5d's 100 s cloud is drawn, pixel for pixel the records path's. Digital
Ambience's flat red in bsr-shot is FXC (wgpu native's D3D12 compiler) dropping the raymarch's frac chain; Chrome and
Firefox draw its streaked picture; what still differs there is the inputs: AudioLink's analysis rows (silent stand-in)
and `_TTS_HeadRotation` (base providers in Vivify property events evaluate as zero). Left: those two inputs, the
game-layer pass's 8-bit precision, FXC's miscompile in comparisons. Section 31; log: docs/Progress.md "Vivify 22".

Status 2026-11-19 (Vivify worker 23, base providers / AudioLink): Vivify property events read Heck's base providers as the game
does (the show's keys on the level's replay each frame, a last write at its own frame; flat lists holding a provider are
definitions): 43a5d's `_TTS_HeadRotation` / `_TTS_ColorL/R`, 43a1f's `_EyePosition`, 43a24's HUD, 4968d's trail
colours. Two engine rules from the game's dumps: Shader.SetGlobalColor stores the colour as given; a material's saved
value counts only for a property its shader declares. AudioLink's analysis (BSAudioLink 1.1.1 = upstream 3.1.2) ported
(bsr_game::audio_link; c23's dumps: history 0.03-0.05, 43a5d's chronotensity increments within 1 %); its page
integration is in but not yet active (open). Left: the page's AudioLink, the game-layer pass's precision, the mips /
MSAA. Section 32; log: docs/Progress.md "Vivify 23".

Status 2026-11-19 (Vivify worker 24, AudioLink in the page): the page runs AudioLink's analysis (rebuild 29; the gate is
gone): a table DFT (f32, wasm simd128) under a 2 ms background budget a frame, the exact recursion advanced with the
fill, the DFT rows' IIR exact, channel 0 shared with the spectrogram and channel 1 kept only for difficulties requiring
AudioLink; rebuild 27's 4.1 ms a frame after the catch-up (23-32 rAF/s in Firefox) became ~0.3 ms (rAF 60). The c23
comparison had shown nothing because held pages (`?t=`, `?bench`) never loaded the song. The page's texture equals
bsr-shot's analysis within f16 (a 44.1 kHz song). Game-layer camera passes counted and prototyped: their colour
precision gains nothing measurable on 43a5d, their single-sample form a little and memory; not ported (env / object
pipeline variants per format and samples). Section 33; log: docs/Progress.md "Vivify 24".

Status 2026-11-20 (Vivify worker 25, determinism / residuals): bsr-shot's run-to-run Vivify differences are on the GPU
side: `bsr-shot --vivify-digest` shows identical CPU state (uniform bytes, draw order, pipelines, poses, particle records,
tessellation headers) for the two images a shot can take; the odd image needs 4x MSAA (1 sample: one image) and shows
under parallel GPU load, intermittently (Repeat 1's driver class). The 28 pairs' residuals ranked: the 43a4a capture is
not comparable natively; 43999's feedback mosaic, 512ea's random rates, 43a4b's hashed streaks and 43a5d's 100 s march
clock are known; new and traced: 43a5d's Scene 1 sky sphere (BeatSaber/Uber) depends on how the Animator's colour
curves are converted (an A/B switch: c13 15-44 -> ~1-2 with plain colours unconverted, but 40 s then too bright: not
landed, the game's values needed), and 43999's 154 s podium. Section 34; log: docs/Progress.md "Vivify 25".

Status 2026-11-20 (Vivify worker 26, 43a5d's sky / 43999's podium and mosaic): the game's renderer property blocks
(capture c26) hold every Animator colour converted gamma -> linear, as ours ([HDR] or not, negative values linearly):
the 43a5d sky's error was a [Gamma] float, BeatSaber/Uber's `_Metallic` (Unity's Standard family), now drawn converted
like a colour (saved values, defaults, SetMaterialProperty): 43a5d's Scene 1 shots 15-44 -> 0.03-0.52 (bsr-shot and the
page), 43a4b's UberFogNT hills 13.6-16.6 -> 10.3-13.9. 43999's 154 s podium: a Blit whose program the device refuses
(FXC's X3511 on VolumetricFog) no longer swaps in an older frame, and Unity 2021 RenderTextures' depth
(`m_DepthStencilFormat`) is read (ShadowTexture is a depth texture again); the page's fog is still too dark there, and
the 135 / 140 s mosaic is open. Section 35; log: docs/Progress.md "Vivify 26".

Status 2026-11-20 (Vivify worker 27, 43999's fog / mosaic): a Blit keeps the camera's own matrices (Unity's
UnityPerCameraRare: Graphics.Blit replaces only the view and projection), and `unity_WorldToCamera` /
`unity_CameraToWorld` are Unity's camera space (+z forward): 43999's VolumetricFog rays were NaN in the page (black
frame); a depth-only RenderTexture's camera now draws the draws that sample it (they read its colour copy): the
ShadowTexture holds the podium and the floor as the game's dump does. 43999 at 154 s: page 45.70 / 38.38 -> 2.65 /
2.57, natively (bsr-shot `--vulkan`) 1.95, the fog's output within 0.0013 linear of the game's. The 135 / 140 s mosaic
is the pcref harness's, not ours: the harness plays between its freezes in a 320 x 180 desktop window at fov 90, and
Vivify sizes its declared textures from that first frame once (`_ScreenTex` 320 x 180 in the dump); bsr-shot's
`--vivify-harness-play` emulates it (c27 4 of 5 shots / c15 4 of 4 closer). A stopped song clock gives the shaders
Unity's `unity_DeltaTime` 0.0001 (the game's dump at timeScale 0). Section 36; log: docs/Progress.md "Vivify 27".

Status 2026-11-30 (Vivify worker 28, the user's playlist 106443 reports): meshes stored with Unity's Mesh Compression
(m_CompressedMesh's packed bit vectors) are decoded, and a draw whose submesh lies past its mesh's index data is dropped
(logged once per mesh) instead of making WebGPU reject the frame's whole command buffer: Light and One of These
Mornings were black (natively bsr-shot panicked). Texture2DArrays convert (pack VERSION 17, `Texture::layers`): Fall
Away's MSDF text drew white squares from the default array. VideoPlayers in MaterialOverride mode play into their
renderer's texture property (Heartbeat's Winamp screens, RSIH's TVs were white); a CustomRenderTexture without an update
material is a RenderTexture (Fall Away's room TV); DXBC `bfi` (Fall Away's Poiyomi Toon programs). Left: RSIH's
Mochie/Water (19 textures, over the 16 limit), compressed skins, CustomRenderTextures with update shaders. Section 37;
log: docs/Progress.md "Vivify 28".

Status 2026-11-30 (Vivify worker 29, the user's reports after rebuild 50; Fall Away against two game captures):
Animator MaterialSlot curves now swap ParticleSystemRenderers' materials too (slot 0 the particles, slot 1 the trails):
Fall Away's hyperdrives drew nothing, their stars / streaks still on the Equal-stencil materials meant for the previous
scene's door. Renderer.enabled curves are carried (pack VERSION 18, `AnimTarget::RendererEnabled`) and applied: Fall
Away's FakeWorld "explosion" cubes stay off from 146.27 s as in the game (they were the user's "too bright"). The page
plays one video element per (clip, clip time) (Heartbeat's three Winamp screens share a clip; the later ones got no
frame in Chrome). Section 38; log: docs/Progress.md "Vivify 29".

## 1. What Vivify is

- **Source**: Aeroluna/Vivify on GitHub (MIT, "Copyright (c) 2021 Aeroluna"), version 1.1.0 (master f83aa3c5,
  2026-05-09). It is part of the Heck suite but lives in its own repository, not in Aeroluna/Heck (whose branches carry
  Heck, Chroma and NoodleExtensions only). Docs: heck.aeroluna.dev/vivify/events and /vivify/getting-started-with-vivify
  (the event page lags the source: it still calls the texture event CreateScreenTexture etc., which the source keeps as
  the event names).
- **Activation**: only on difficulties that REQUIRE "Vivify" (`FeaturesModule.Condition: capabilities.Requirements
  .Contains("Vivify")`; a suggestion is not enough), and only on v3+ maps. Many Vivify maps ship "No Vivify" /
  Lawless difficulties without the requirement: those play without any Vivify content in the game too.
- **The test score 28168555** is on Stained, Brutal Calamity (BeatSaver 475ef) **Lawless ExpertPlus**: that difficulty
  has no requirement and 0 Vivify events, so the game shows no Vivify content either; the viewer is already right for
  it. The map's Vivify difficulties (Standard / NoArrows, all five) carry 8 events: 4 TextMeshPro "Phase N" title
  prefabs, 7 s each (18 s, 194 s, 343 s, 613 s). A Standard ExpertPlus replay: 25006774.

## 2. Events (Vivify 1.1.0 source)

| event | what the game does | viewer status |
|---|---|---|
| InstantiatePrefab {asset, id, track, position, localPosition, rotation, localRotation, scale} | every prefab is instantiated inactive at load; the event activates it with its TransformData; animators / particle systems / video players get song-synced (speed = song speed, Animator.Update(startTime)); a second live `id` throws at load (event lost); left-handed: a mirrored parent | prototype: meshes + materials, static transforms; not: track, animators, particles, video, left-handed |
| DestroyObject {id or [ids]} | destroys a prefab, a CreateCamera camera or a CreateScreenTexture texture by id | prototype: prefabs |
| SetMaterialProperty {asset, duration, easing, properties[]} | on the material ASSET (every renderer sharing it): Texture (asset path), Float, Color (Material.SetColor: gamma -> linear), Vector, Keyword (>= 1 enables); a point definition with a duration runs a coroutine writing Interpolate(Easing(elapsed / duration)) each frame while elapsed < duration, oldest coroutine first; duration 0: Interpolate(1) | prototype: Float / Color / Vector, seek-pure (bsr-game vivify.rs); not: Texture, Keyword (variants are chosen at load) |
| SetGlobalProperty {duration, easing, properties[]} | Shader.SetGlobal* (restored at the level's end) | prototype: values (material values win, as a material's own property does) |
| Blit {asset, priority, pass, order, source, destination, duration, easing, properties} | a post-process entry for `duration` beats (0 = one frame); order BeforeSkybox ... AfterMainEffect (default AfterMainEffect: after the game's bloom); source / destinations `_Main` (the camera) or declared textures / camera textures; higher priority first, equal priorities in event order; pass -1 = every pass | prototype: AfterMainEffect, _Main -> _Main, all passes or one |
| CreateScreenTexture {id, xRatio, yRatio, width, height, colorFormat, filterMode} | a global render texture of the screen's size / ratio | not yet |
| CreateCamera {id, texture, depthTexture, properties} | a second camera rendering the scene into a global texture (culling by track: whitelist / blacklist) | not yet |
| SetCameraProperty {id, properties: depthTextureMode, clearFlags, backgroundColor, culling, bloomPrePass, mainEffect} | per camera | not yet |
| SetAnimatorProperty {id, duration, easing, properties: Bool / Float / Integer / Trigger} | on every Animator of the prefab | not modelled: 0 events in the corpus, and no surveyed controller has parameters (Vivify 2); the prefabs' Animators play their default states (section 6) |
| AssignObjectPrefab {loadMode, colorNotes / bombNotes / burstSliders / burstSliderElements {track, asset, anyDirectionAsset, debrisAsset}, saber {type, asset, trailAsset, trail* }} | custom note / bomb / chain / debris models by track (per-instance _Color, _Cutout, _CutoutTexOffset, _CutPlane), custom sabers and trails | Vivify 3: notes (directional / any direction), bombs, chain heads / links, their debris, sabers (SetSaberManyColor _Color); a track's set {null} at its first assignment, Single (the default) clears, Additive adds, a set without null hides the object's renderers; pooled instances parented under the cube / debris mesh / saber with the object's MPB. Not yet: the trail lists (FollowedSaberTrail; the saber's own trail stays) |
| SetRenderingSettings {renderSettings / qualitySettings / xrSettings: ...} | RenderSettings (ambient, fog, skybox material, sun), QualitySettings (shadows, AA, ...) | Vivify 3: renderSettings values (constants / coroutines as material properties); the flat ambient (ambientMode 3) as the ambient probe's constant SH term, unity_Ambient*; not yet: trilight / skybox probes, fog, skybox, sun, the quality / XR settings |

Mod behaviour worth knowing (kept as intended; upstream report draft in Progress.md): an animated property's
coroutine stops at `elapsed >= duration` WITHOUT writing the end point, so the property keeps the last frame's value
(the viewer takes the end point). Durations use the BPM at the event (`60 * d / currentBpm`), not the BPM map.

## 3. Bundles

- **Files**: `bundleWindows2019.vivify` (Beat Saber 1.29.1), `bundleWindows2021.vivify` (1.30+: what PC players load),
  `bundleAndroid2021.vivify` (Quest). Vivify itself only ever loads the Windows bundle of its build
  (`BUNDLE_SUFFIX = "Windows2021"`).
- **CRC rule**: `AssetBundle.LoadFromFile(path, crc)` with Info.dat `_customData._assetBundle._windows2021` (unless the
  game runs in Heck's debug mode). Measured: the value is the **CRC-32 (IEEE) of the bundle's uncompressed block data**:
  25 / 25 corpus bundles equal their Info.dat value (`bsr_vivify::crc32(&bundle.data)`).
- **Remote bundles**: when the map folder has no bundle, Vivify (with the player's consent) GETs
  `https://repo.totalbs.dev/api/v1/bundles/<crc>` -> JSON `{downloadUrl}` and saves the bundle. **The most played
  Vivify maps rely on it**: the Extra Sensory II pack (43a1f, 6 486 upvotes, the top-rated Vivify map) ships no bundle
  in its zip. Vivify 2: the repository also holds the Android bundles by their own CRC (Info.dat `_android2021`), the
  downloadUrl is `https://cdn.repo.totalbs.dev/<crc>.vivify`; neither host sends CORS headers (a page on
  replayx.beatleader.com gets `MissingAllowOriginHeader`); BeatLeader's map folder mirror (cdn.maps.beatleader.com,
  ACAO `*`) has no `.vivify` files (404).
- **Format facts** (all 25): UnityFS, LZMA-compressed as ONE block (Unity's default BuildAssetBundleOptions) with an
  LZ4HC block-info; the Windows bundles (both 2019 and 2021 names) are built with Unity 2019.4.28f1 (UnityFS v7,
  SerializedFile v21), the Android ones with 2021.3.16f1 (v8, v22). Type trees are kept (needed: no class layout is
  hard-coded). Path ids are the same in the Windows and Android builds of a map (shaders matched by path id).

## 4. Corpus survey (10 maps, BeatSaver `vivify=true`, 154 maps listed)

Maps: 475ef Stained Brutal Calamity (the test map), 43a1f Extra Sensory II "you" (top rated), 4968d Aether, 4a2b3
Turret Orchestra (Portal), 512ea Sweet Memories, 4d482 Human, 4772e Decimate, 49330 Colorblind, 475ea The Devourer of
Gods, 4bd60 The Snail. Per map the Vivify difficulty with the most events (scripts and outputs: Progress.md).

**Events: maps using it (of 10) / events**

| feature | maps | events |
|---|---|---|
| InstantiatePrefab | 10 | 221 (202 with a track, in 7 maps) |
| SetMaterialProperty | 6 | 1 104 (Float 1 122 props, Vector 178, Color 205, Keyword 6) |
| Blit | 6 | 22 (all AfterMainEffect, `_Main` -> `_Main`) |
| DestroyObject | 6 | 34 |
| AssignObjectPrefab | 5 | 1 383 (colorNotes 1 380, burstSliders 4, saber 3) |
| SetRenderingSettings | 4 | 4 (ambient, fog, shadows, AA) |
| SetCameraProperty | 2 | 2 (depthTextureMode) |
| SetGlobalProperty, SetAnimatorProperty, CreateCamera, CreateScreenTexture | 0 | 0 |

**Bundle content (Windows 2021, 9 maps with a bundle in the zip)**: every map: GameObject, Material, Shader; 8:
MeshRenderer + Transform; 7: Animator / AnimatorController / AnimationClip, MeshFilter, Texture2D; 6: Mesh; 4:
MonoBehaviour (TextMeshPro, other scripts), ParticleSystem; 3: Cubemap, Light, TextMesh / UI text (CanvasRenderer /
RectTransform), colliders; 2: SkinnedMeshRenderer, Font; 1: VideoPlayer + VideoClip (an mp4 in the bundle),
ReflectionProbe, RenderTexture, Texture3D. Texture formats: Windows DXT1 / DXT5 / BC4 / BC5 / BC7, RGBA32, Alpha8 and
**Crunched DXT** (4a2b3: 20 textures); Android ETC_RGB4 / ETC2_RGBA8 / crunched ETC, no ASTC in this corpus.
Shaders: 165 (Windows), most of them **Poiyomi** toon / pro "locked" variants (VRChat's shader, often 100-700 variants
each), image effects, TextMeshPro, Unity built-ins (Standard, particles); geometry-shader wireframes (5 shaders / 10
programs in the Windows bundles, 3 / 6 in the Android ones).

**Coverage ranking** (what to build first): (1) InstantiatePrefab with static meshes + materials (10/10), (2) prefab
tracks (7/10 maps, 202 events; cheap: Heck's track values exist), material property animation (6/10) and
AfterMainEffect Blits (6/10), (3) Animator playback (7/9 bundles: prefabs whose scenes switch by animation), (4)
AssignObjectPrefab note models (5/10), (5) particles (4/9), (6) text (3/9, incl. the test map), (7)
SetRenderingSettings ambient (4), skinned meshes (2), cameras / screen textures (2 / 0), video (1).

## 5. Getting the content into the engine: measurements

### Shaders

| path | rate on the corpus | notes |
|---|---|---|
| Android GLES3 / GLES 3.1 GLSL -> rewrite to Vulkan GLSL 450 -> naga -> WGSL (bsr-vivify glsl.rs) | **5 302 / 5 314 programs (99.8 %)** (all variants incl. stereo / instancing) parse, validate, emit WGSL and re-parse + re-validate as WGSL; **121 / 124 shaders** convert every mono variant | failures: 6 INSTANCING_ON variants (naga's std140 stride of struct arrays; the mono variants convert), 6 programs of the 3 geometry-shader wireframe shaders (refused: WebGPU has no geometry stage). ~10 ms / program natively incl. the double validation; the variants a map uses: 6-39 programs, 24-330 ms |
| Windows DXBC (SM4 / 5) -> WGSL (bsr-vivify dxbc.rs, Vivify 4) | **6 160 / 6 168 mono programs** of 9 Windows bundles (both stages, every variant) translate alone and validate (naga); the 8 left: 4 geometry programs (wireframes / grass), 4 using SV_RenderTargetArrayIndex (a "_VR" shader). On 475ea / 4d482 / 512ea / 43a4b / 4fb7e every drawn program is DXBC (6 / 15 / 75 / 22 / 9) | census: 82 distinct opcodes over 5 122 mono programs (bsr-vivify examples/dxbc_ops.rs). Constant buffers named from Unity 2019's inline subprogram parameters (the pass's name table; the C# DxbcRestorer reads the 2021.2+ blobs instead) |
| Vulkan SPIR-V (Android bundles also carry it, SMOL-V packed) | not tried | needs a SMOL-V decoder; naga's spv-in then |

Conventions: the GLES programs are GL-convention (clip z in [-w, w], not reversed; render textures stored bottom-up).
The converter wraps `main`: `z' = (w - z) / 2` turns an OpenGL projection into exactly this engine's reversed-Z depth
(same near / far), and `vivify_frame.y` flips y when the target is GL-oriented; `gl_FragCoord` is given GL's
bottom-left origin and depth. The engine feeds Unity's GL matrices (unity_MatrixV right-handed, glstate_matrix_projection
= the OpenGL projection, `_ZBufferParams` GL). DXBC programs would be D3D-convention (UV starts at top, reversed Z):
closer to this engine, but Unity's D3D render-texture flip rules would then have to be emulated instead.

### Bundles, textures, load time

- **Parse** (UnityFS + LZMA + SerializedFile, bsr-vivify bundle.rs / serialized.rs, natively): 0.9 MB bundle 140 ms;
  4.5 MB (37 MB unpacked) 500 ms; 12.7 MB 850 ms; both bundles of Human 1.9 s. Reading every object through its type
  tree: 1-420 ms per bundle. Every object of the 25 bundles reads (one Font class fixed during the survey).
- **Chrome** (the prototype, wasm, `objects` setup step = Vivify attach: parse both bundles, build, convert, upload):
  475ea 0.58 s (2 x 0.9 MB), 512ea 3.3 s (4.5 + 5.8 MB), 4d482 4.0 s (12.7 + 12.9 MB) — in one setup slice today.
- **Textures**: the Windows bundle's BC textures upload as they are (WebGPU `texture-compression-bc` on desktop);
  phones need a CPU decode (bsr-pack bcn.rs exists); crunched DXT needs a crunch decoder (not written).
- **wasm size**: the converter (naga glsl-in + validator + wgsl-out) and the bundle reader add **1.98 MB raw / 0.68 MB
  gzip** (the same tree without / with the feature: 5.41 -> 7.39 MB raw, 1.64 -> 2.32 MB gzip, +42 % gzip). Hence the
  `vivify` cargo feature (off in the default web build).
- **Vivify 2 (the split)**: LZMA is this crate's own decoder (src/lzma.rs, byte-identical to lzma-rs on the six bundles
  of 475ea / 4d482 / 512ea, 1.2-1.8x faster) and stops at the end of the last node the role needs: the Windows bundle up
  to its `.resS` (a VideoClip's `.resource` follows it), the Android bundle up to its serialized file. Natively Human's
  bundles went from 842 + 851 ms to 48 + 44 ms (12.7 MB of mp4 per bundle never decoded), 512ea's from 481 + 580 to
  236 + 104 ms. Long integer arrays are read as raw words (a streamed clip's 1.2 M words were one Value each). Main
  module 5 782 686 -> 6 163 779 bytes raw (+381 KB), 1 702 734 -> 1 830 927 gzip-9 (+128 KB: the renderer, the pack's
  serde tables, bsr-game's VivifyShow); the lazy module 2 191 142 raw / 723 580 gzip-9. Time-to-play: Progress.md
  "Vivify 2".

### The options

| | (A) offline pack | (B) in-browser | (C) hybrid |
|---|---|---|---|
| what runs where | a converter service turns the bundles into a `.bsviv` pack (WGSL, engine-layout meshes, upload-ready textures, prefab / material / animation tables), cached on a CDN by CRC | everything in wasm: UnityFS + LZMA, type trees, GLSL -> WGSL (naga), BC upload | the browser path, plus the pack cache when present (and the only path for what the browser cannot do) |
| shaders | any path, incl. DXBC (a Rust translator or HLSLcc + C# tooling) | GLSL only: needs the Android bundle (7 / 9 maps here) | both |
| load | a gzip fetch, no LZMA, no conversion (estimate: the env packs' 0.1-0.3 s for this size) | 0.6-4 s on this machine (measured), more on phones | fast when cached |
| size | only what is used, but BC textures and meshes stored raw: Human ~3.3 MB before compression (0.85 MB textures, ~2.1 MB meshes, 0.26 MB WGSL) vs 25 MB of zipped bundles (both carry a VideoClip, and every variant); DoG ~3.5 MB vs 1.7 MB; Sweet Memories ~15 MB vs 10 MB (measured before gzip: LZMA beats gzip on BC data) | the zip's bundles (already downloaded with the map) + 0.7 MB gzip of wasm, lazily | both |
| needs | a service on map upload or first view, CDN storage; remote-bundle fetching server-side | nothing hosted (CORS: BeatSaver CDN ok); remote bundles need a proxy | both |
| complexity | converter + pack format + service | already prototyped | most |

### Recommended architecture

(Vivify 2: (B) is built as described: the lazy module, the pack format that (A) would store, the engine fed by it;
the measured time-to-play keeps light maps under a second and puts a heavy one (512ea) at +3.5 s, so (A)'s stored
packs are the next step for such maps: Progress.md "Vivify 2", the stored-pack plan.)

**(C) built in this order**: ship (B) first (it is what the prototype is, needs no hosting, and covers the 7/9 bundled maps
that ship an Android bundle, with 99.8 % of their programs converting), as a **lazily loaded second wasm module** (`bsr-vivify-web`, fetched only for
difficulties that require Vivify, so the 0.7 MB never reaches other replays); then the **DXBC -> WGSL translator**
(removes the Android dependency and matches the PC look exactly: the Windows bundle is what PC players see); then the
**offline pack cache** (same Rust crate as a CLI / Worker job: fast loads, phones, remote bundles, maps too big to
convert in the browser). The engine side is the same for all three: a converted-material renderer fed by tables.

## 6. Engine design

- **Materials** (bsr-engine vivify.rs): one pipeline per (program, render state, target); the render state comes from
  the pass (blend / ZWrite / ZTest / Cull / Offset / ColorMask, property-driven values `[_SrcBlend]` resolved from the
  material's floats; ZTest flipped for reversed Z as Unity does on D3D11). Bind group 0 is laid out by the converter's
  reflection: 0 = VivifyFrame, 1 / 2 = the stages' loose uniforms, 3+ = Unity's named blocks (UnityPerDraw ...), 16+ =
  texture / sampler pairs. Every uniform member is filled by name (Vivify 4: resolved once per draw into a fill plan,
  section 13): HLSLcc matrices (`hlslcc_mtx4x4<name>`
  = columns), Unity built-ins (unity_ObjectToWorld / WorldToObject, unity_MatrixV / VP, glstate_matrix_projection,
  _Time / _SinTime / _CosTime / unity_DeltaTime, _WorldSpaceCameraPos, _ProjectionParams, _ScreenParams,
  _ZBufferParams, unity_WorldTransformParams, SH / light / fog = 0), then the material: the event value
  (SetMaterialProperty), the material's own float / color (non-[HDR] colors gamma -> linear) / `<tex>_ST` /
  `<tex>_TexelSize`, a global (SetGlobalProperty), the shader's property default. Variant = Unity's pick over the
  material's keywords + DIRECTIONAL / LIGHTPROBE_SH, never a stereo / instancing variant when a mono one exists.
- **Passes**: forward-base only (no LightMode, Always, ForwardBase, SRPDefaultUnlit). Next: ForwardAdd for prefab
  Lights, ShadowCaster when a light casts shadows, GrabPass (`_GrabTexture`: the engine has a grab copy at queue
  3003 already), `_CameraDepthTexture` (the soft-depth pass exists) when SetCameraProperty asks for depth.
- **Draw order**: the main pass's render-queue segments (Vivify draws after the environment and objects of the
  segment); transparent queues back to front by the node's position.
- **Blits**: a chain after the MainEffect composite (renderer.rs hook): the composite goes into the chain's texture,
  is flipped to GL orientation, each pass ping-pongs (Graphics.Blit's quad, `_MainTex` / `_MainTex_TexelSize`), the
  result is flipped back into the frame. The other orders map onto the main pass (BeforeOpaque = before segment 0,
  AfterOpaque = after the opaque segments, BeforeMainEffect = on the resolved scene before the bloom, keeping its
  alpha = the bloom mask). CreateScreenTexture = named chain textures (global by name for the shaders).
- **Prefabs** (feasibility): Transform hierarchies and MeshRenderer / MeshFilter: done. SkinnedMeshRenderer: bind
  poses + bones from the Transform tree, CPU or vertex-shader skinning: medium. Animator: AnimatorController state
  machine (default state, transitions on parameters / exit time) + AnimationClip curves (transform TRS, m_IsActive,
  material properties through `material._Prop` bindings, blend shapes): medium-large, the most valuable after the
  basics (7/9 bundles). ParticleSystem: bsr-particles already simulates Unity particle systems for the environments
  (its modules, RNG, curl noise are game-verified): adapt its input from the serialized ParticleSystem object:
  medium. TextMeshPro: glyph layout from the TMP_FontAsset (MonoBehaviour type tree) + the SDF shader (converted like
  any other): medium. TextMesh (legacy): Font character rects: small. Lights: _LightColor0 / _WorldSpaceLightPos0
  from a prefab's directional Light; point / spot via ForwardAdd: medium. VideoPlayer: the VideoClip's mp4 bytes into
  an HTMLVideoElement (the Cinema worker's layer can host it): medium. Colliders / scripts: ignored (no physics in a
  replay).
- **Cameras**: CreateCamera = another render of the scene (main pass lists, culling by the tracks' objects) into a
  named texture; expensive, rare in the corpus (0).
- **Tracks**: prefab tracks reuse Heck's TransformController values (bsr-game heck), as environment objects do.
- **Loading (Vivify 2)**: bsr-engine `VivifyLoad::step(budget)`: the pack's table sections (one JSON section per
  item), textures, meshes, shader modules, every draw's buffers and bind group, then every pipeline primed through
  async_pipelines.rs (Dawn compiles them on its threads; the page polls once per frame) and created once all resolved.
  Main-thread slices of 8 ms (the longest measured: 10-15 ms); the replay starts when the content draws.
- **Animator (Vivify 2)**: Vivify's AnimatorSyncController is added to an already active GameObject, so Zenject runs
  its Awake (`Animator.Update(SongTime)`) before Construct sets SongTime: Update(0); from then on the Animator advances
  by the song's delta each frame. So a state plays `song time - the InstantiatePrefab event's time` seconds in. The
  clip lengths agree: 475ea's P1 / P2 clips last 290.07 / 349.92 s = their prefabs' lifetimes (0-289.89, 289.89-639.79).
  Per layer the default state's clip (looped clips wrap over [start, stop], others hold the last frame; state speed and
  cycle offset applied), evaluated from the song time each frame (seek-pure): Transform position / rotation / Euler /
  scale, m_IsActive, material properties (the renderer's animated property block: above the event's material value;
  colors linearized as Material.SetColor does), material slot swaps (PPtr curves: a draw per material a slot can show).
  Not modelled: transitions (4a2b3's six exit-time transitions to Exit are the only ones in 6 surveyed bundles; none has
  parameters), blend trees of several clips, particle-system and other component curves, root motion.
  The binding rules are read off the data (bsr_vivify::anim docs): a material curve's attribute = (CRC-32(name) &
  0x0FFFFFFF) | kind << 28, kind 0-3 vector x..w, 4-7 color r..a, 8 float (all 37 attributes of 475ea / 4d482 / 512ea
  resolve).
- **Shader time (Vivify 2)**: a map's shaders read Unity's raw `_Time.y` = Time.timeSinceLevelLoad (the WebParityProbe
  dump's `shaderTime`), Beat Saber's own `_Time.y + _TimeHelperOffset.y` minus the offset (-0.35 / -0.39 s in the pcref
  runs). The renderer passes its shader clock; `VivifyRenderer::time_helper_offset` (bsr-shot: from the probe dump;
  the page: 0).

## 7. Hosting needs

- In-browser (phase 1): nothing new; the map zip is already fetched from BeatSaver. The lazily loaded wasm module is
  a static file next to bsr_web_bg.wasm (site/src/app/pkg-vivify, built by the deploy workflow).
- Bundles of a replay that plays from BeatLeader's map folder mirror (every ?scoreId= replay): the mirror has no
  `.vivify` files today, so the page falls back to the repository (CORS-blocked) and then the BeatSaver zip whole (2.9 to
  50 MB). Ask: mirror the two bundles with the folder's other files (cdn.maps.beatleader.com/<hash>/bundleWindows2021.vivify
  and bundleAndroid2021.vivify; the page asks there first).
- Remote bundles (Extra Sensory II and other repository maps): `repo.totalbs.dev` / `cdn.repo.totalbs.dev` send no CORS
  headers (checked 2026-11-12): a BeatLeader-hosted copy by CRC (`<mirror><crc>.vivify`, site/src/app/net.js VIVIFY_MIRROR) or a
  proxy; the page's code path takes such a URL first.
- Pack cache (phase 3): a converter run on BeatSaver upload (BeatLeader already ingests maps) or on first view, writing
  `<crc>.bsviv.gz` to cdn.envs.beatleader.com (or R2); invalidation by CRC is free (a changed bundle has a new CRC).
- Licensing: maps redistribute third-party shaders (Poiyomi Pro is a paid product; "locked" variants are compiled
  copies). Serving converted shaders from a BeatLeader CDN is a redistribution question; converting in the user's
  browser from the zip the user already downloaded is not.

## 8. Phases and estimates (one worker, working days)

| phase | content | estimate |
|---|---|---|
| 1. Static Vivify (prototype -> production) | (Vivify 2 done: lazy wasm module, worker, sliced setup, async pipelines) lazy wasm module; setup in slices (LZMA and conversion off the frame); Texture / Keyword properties (re-pick variants); every Blit order, sources / destinations, CreateScreenTexture, DestroyObject of textures; GrabPass + _CameraDepthTexture; prefab tracks; left-handed mirror; crunch textures; prefab Lights + SetRenderingSettings ambient; pipeline creation guarded by error scopes; tests (bundle fixtures) | 6-8 (Vivify 5: prefab tracks, GrabPass, pipeline / module failures dropped per pipeline (error scopes natively, rejected asynchronous compiles in the browser); Vivify 7: _CameraDepthTexture, Texture / Keyword properties, BeforeMainEffect / AfterMainEffect Blits with sources / destinations, CreateScreenTexture and DestroyObject of textures; left: the other Blit orders, left-handed mirror) |
| 2. DXBC -> WGSL | SM4/5 decoder, the 79 corpus opcodes to WGSL (or naga IR), cbuffer naming from the 2019 inline parameters, D3D render-texture conventions; validate on the corpus against the GLSL path | 6-10 (Vivify 4: done; Vivify 5: switch, indexable temps, geometry programs (triangles in, strips out); left: hull / domain, point / line-input geometry, call, structured buffers, gather, lod) |
| 3. Animator | AnimatorController + clips (TRS, activity, material curves), SetAnimatorProperty, song-synced speed | 5-8 (Vivify 2: default states, clips, activity, material values and slots done; Vivify 8: transitions / parameters / SetAnimatorProperty (state machines planned per instance), humanoid (muscle) clips, ParticleSystem curves (emission rate); Vivify 10: the systems' animated simulationSpeed; left: force curves (43a4b's dan_p, no capture), twist distribution; IK goals, mirroring, additive / masked layers unused by the 25 maps) |
| 4. AssignObjectPrefab | note / bomb / chain / debris prefabs by track with the per-instance properties, sabers + trails | 4-6 (Vivify 3: all but the trails; Vivify 5: trails, Noodle's cutout rule) |
| 5. Particles | the bundle's ParticleSystem into bsr-particles, its renderer modes | 5-10 (Vivify 3: the systems, Billboard / Stretched / Horizontal / Vertical / Mesh on the CPU; Vivify 4: GPU expansion; Vivify 6: TrailModule, custom vertex streams, late activation, safety limits; Vivify 8: pose history (world-space simulation / worldSpace trails of moving nodes), dead particles' trails, vertices by minVertexDistance, death sub-emitters, orbital / radial velocity of Local-space systems, own simulationSpeed of late-activated systems; Vivify 10: the End/Lines rule (an animated simulationSpeed), constant orbits in closed form, tables filled ahead, mesh shape (4968d); left: World-space orbital velocity, mesh distribution, collision sub-emitters (43999: World collisions), rateOverDistance (none in the top 25)) |
| 6. Text | TextMeshPro + TextMesh | 3-5 (Vivify 6: TextMeshPro baked, hidden from 1.42.1 as the game does; left: TextMesh, Canvas UI text: none in the top 25) |
| 7. Rest | cameras, SetCameraProperty, skinned meshes, video, reflection probes, shadows | 6-10 (Vivify 5: skinned meshes; Vivify 6: VideoPlayer (RenderTexture mode, page only), RenderTexture assets; Vivify 7: the camera depth texture, the main camera's culling, vertex lights; Vivify 8: the video's LZMA decode resumed from the prefix; Vivify 10: the video in Firefox (ImageBitmaps), new frames only; Vivify 9: prefab cameras into RenderTextures (depth-only ones as depth, photos re-drawn after a seek), the game's GameCore lighting state (the Flat ambient by default, Trilight), pipelines off the load; left: CreateCamera, ForwardAdd, shadows, reflection probes) |
| 8. Pack cache + hosting | converter CLI / service, pack format, CDN, remote bundles | 3-5 + BeatLeader's side (Vivify 2: the pack format, the in-process converter and the remote-bundle path done; CLI wrapper, CDN and hosting left) |

## 9. Risks

- **Unconvertible shaders**: geometry / tessellation stages (WebGPU has none: 3-5 shaders here, wireframe effects and
  43a4b's grass; emulation = a compute pre-pass per draw); stereo-only variants (none seen: every shader had a mono
  variant). Since Vivify 4 an AssignObjectPrefab prefab nothing of which converts leaves the standard object visible.
- **Compute shaders**: Vivify has no compute event; bundles carry none here. A ComputeShader asset would need WGSL
  compute + a dispatch hook nobody calls.
- **Fidelity**: GLES variants are Quest builds (SHADER_API_MOBILE paths, half precision on device, other quality
  tiers): close to the PC look, not equal; phase 2 fixes it. Lighting / shadows / reflection probes of Poiyomi-style
  lit shaders are approximate until lights are fed.
- **Performance**: Poiyomi passes are heavy. Vivify 4: fill plans, the uniform arena and shared frame blocks, the
  particles' compute expansion, the property-event index (section 13); left: the particle simulation's cost on a
  system first drawn long after its prefab's start (bsr-particles is seek-pure: 512ea at 209.8 s, one 1.5 s frame).
  Load: LZMA and conversion run in the lazy module's worker (Vivify 2).
- **Mobile**: no BC (CPU decode or the Android bundle's ETC / ASTC, which needs decoders), memory (bundles unpack to
  20-40 MB), shader compile time.
- **Remote bundles**: the most popular Vivify pack depends on a third-party host.
- **Animator-driven maps** looked wrong until phase 3 (512ea instantiates all five of its scenes at beat 0 and switches
  them by animation: the prototype drew them all at once). Vivify 2 plays the default states: Human 85.0 -> 3.4, DoG
  11.8 -> 4.3 mean |d| vs the game.

## 10. Prototype (this round)

- `crates/bsr-vivify`: UnityFS (LZ4 / LZ4HC / LZMA), SerializedFile with type trees -> `Value`, AssetBundle container,
  typed views (prefab trees with built-in meshes, meshes with every vertex format, materials, Texture2D / Cubemap),
  the Shader object (platform blobs, subprograms, variants for 2019.4 and 2021.3 parsed forms), GLES3 -> WGSL with
  reflection, the scene builder (`VivifyAssets::build`), examples (dump, shaders, convert, prefabs, scene, dxbc_ops),
  tests.
- `crates/bsr-game/src/vivify/`: the events, seek-pure (prefab lifetimes, property values, active Blits), unit tests.
- `crates/bsr-engine/src/vivify/` (feature `vivify`; `vivify_off.rs` without): GPU upload, the material renderer, the
  Blit chain, `attach` (a session's Vivify from the map zip); renderer.rs hooks (prepare, the queue segments, the
  post chain). bsr-native renders Vivify; the web build with `-- --features vivify`.
- Screenshots and numbers: Progress.md "Vivify 1".

## 11. Production (Vivify 2)

- `crates/bsr-vivify` (feature `convert`, default): src/lzma.rs (the prefix LZMA decoder), scene.rs (the events' prefabs /
  materials / meshes / textures as pack tables; properties no program reads dropped), anim.rs (controllers, clips),
  convert.rs (`convert(windows, android, request, clock) -> pack bytes`, with per-step timings). Without the feature:
  pack.rs only (the format, its reader, `eval_curve` / `clip_time`): what bsr-engine links.
- The pack (`BSRVIVPK`, version 1): a small JSON header (stats, log, section table) + a data area: the table sections
  (textures, meshes, programs, shaders, materials, prefabs, animation) as JSON blobs, WGSL texts, vertex buffers in the
  engine's 184-byte layout, index buffers, texture levels ready for write_texture, curve keys (time + 4 cubic
  coefficients). Stored packs would be the same bytes (`<crc>.bsviv`, gzip on the CDN).
- `crates/bsr-vivify-web` (cdylib): `convert(windows, android?, request JSON) -> pack`; built with
  `wasm-pack build crates/bsr-vivify-web --target web --out-dir ../../site/src/app/pkg-vivify --release`.
- `crates/bsr-engine/src/vivify/` (always compiled): `request(map)` (the show + the converter's request, None
  without the requirement), `VivifyLoad` (sliced setup), `VivifyRenderer` (draws, Animators, Blits);
  `convert_map` / `attach` under feature `vivify` (bsr-shot / bsr-native convert in-process). vivify_off.rs is no
  longer compiled (since removed).
- bsr-web: `vivify_request()`, `vivify_begin(pack)`, `vivify_step(ms)` (0 / 1 waiting for compiles / 2 done),
  `vivify_report()`; the feature `vivify` is gone (the renderer is always in).
- web: vivify.js (bundles: map files, CustomLevels folder, mirror, repository by CRC, BeatSaver zip; the worker; the
  slices; `__bsr.vivify`), vivify-worker.js (module worker importing pkg-vivify; one per conversion), main.js (imports
  vivify.js only when `vivify_request()` is not null; the replay waits for `l.vivifyDone`), net.js (`vivifyRepoBundle`, VIVIFY_MIRROR, totalbs.dev through the dev proxy), tools/serve.py (the
  proxy allows totalbs.dev).

## 12. Objects, lights, particles (Vivify 3)

- **AssignObjectPrefab**: bsr-game `VivifyShow::assigns` (AssignEvent per slot: color notes, any-direction notes,
  bombs, chain heads / links and their debris by track; SaberA / SaberB prefab and trail lists) and `pools(slot, track,
  t)`; bsr-engine `ObjectSkins` resolves them against the pack (an asset the bundle lacks is a null pool) and is shared
  with the objects renderer (`Renderer::set_vivify`): ObjectRenderer::update leaves out a note / debris piece / saber
  whose sets have no null pool (the hijackers' hideOriginal) and lists a `SkinnedObject` per prefab pool (the parent
  transform: the note cube's world matrix, the debris mesh child's, the Saber's; the MaterialPropertyBlock: the
  linear _Color, _Cutout, _CutoutTexOffset, debris _CutPlane, the saber's SetSaberManyColor _Color; the Animators'
  start: the note's spawn time, the cut, the assignment). The Vivify renderer draws one pooled instance per entry
  (made on demand, one prewarmed per prefab at load so its pipelines prime with the load's). The request names the
  assigned prefabs (and trail materials), so the converter writes them.
- **Stencil**: the pass's `stencilOp` (both faces) / `stencilOpFront` / `stencilOpBack` with property-driven values
  (`[_SRef]` ...), in the pipeline's depth-stencil state, the reference set per draw. 512ea's TV screens are stencil
  windows into its skies (the sky spheres test NotEqual / Equal 45 against the screens' Replace).
- **Lights**: per frame the brightest enabled directional Light (render mode Auto / Important) on an active node of an
  active instance: _WorldSpaceLightPos0 = (-forward, 0), _LightColor0 = linear(color x intensity) (built-in
  pipeline, lightsUseLinearIntensity off). Point / spot lights (ForwardAdd), shadows, light cookies: not done.
- **Ambient**: SetRenderingSettings' `renderSettings` values are properties of `Target::RenderSettings`; ambientMode 3
  (Flat) gives the ambient probe's constant term (unity_SHAr/g/b.w = linear ambientSkyColor; ambientIntensity is the
  skybox source's multiplier, not applied to Flat), unity_AmbientSky / Equator / Ground the linear colors. Before any
  event the ambient stays 0 (Beat Saber's own RenderSettings are not known here).
- **Particles**: the converter writes each ParticleSystem as bsr-particles' tag (bsr-vivify assets/particles.rs: the environment
  exporter's `extras.psys` form) with its renderer's material and meshes (Node.particle); the engine builds one
  bsr_particles::ParticleScene per instance, runs each drawn system at `song time - activation` through the scene's
  control-time entry (ParticleSystemSyncController's song-synced speed), expands the records into the pack's vertex
  layout (world space; unity_ObjectToWorld = identity) as custom_particles.wgsl does (Vivify 4: a compute pass,
  bsr-engine vivify/particles/, from the uploaded records), and draws them with the material's passes.

## 13. DXBC programs and the frame cost (Vivify 4)

- **Translator** (bsr-vivify dxbc.rs, clean-room from Microsoft's documentation of the DXBC container and the shader
  model 4 / 5 assembly and token format): the container's chunks; ISGN / OSGN (/ OSG5, ISG1, OSG1) signatures; the
  SHDR / SHEX tokens (opcode tokens with their extended tokens, operands with selection modes, index representations
  and modifiers, the immediate constant buffer); per stage a WGSL module whose registers are `vec4<u32>` lanes viewed
  as f32 / i32 / u32 by `bitcast` per instruction (integer bit patterns survive moves and selects); constant buffers as
  `array<vec4<u32>, N>` bound by Unity's names: Unity 2019 stores each subprogram's parameters inline
  (`m_ConstantBuffers` with byte offsets, `m_ConstantBufferBindings`, `m_TextureParams` with the paired sampler,
  `m_Samplers`: inline sampler states, packed), named by the pass's `m_NameIndices` (PassDesc.names). Reflection as the
  GLSL path's (blocks with members and offsets, texture slots by name, vertex inputs by semantic) plus
  `Reflection.samplers` (inline states) and `Reflection.d3d`. A named constant buffer is one block for both stages,
  each stage's `$Globals` its own. Varyings travel at their vertex-output register's location (fxc packs the shared
  v2f struct identically for both stages), flat (`vec4<u32>`) when the pixel stage declares them constant.
  Implemented: the corpus's 82 opcodes and the simple neighbours (round modes, imin / imax / umin / umax, ineg, retc,
  continuec, sample_b / sample_c, countbits, f32tof16 / f16tof32); refused (the program falls back to GLSL): geometry /
  hull / domain programs, switch, call, indexable temps, structured buffers and UAVs, gather, lod, relative input
  indexing, SV_RenderTargetArrayIndex. The WGSL is parsed and validated by naga before it enters the pack.
- **Conventions**: the programs see what Unity feeds D3D11 while Beat Saber's camera renders into a render texture:
  the GPU projection (flipped in y, clip z mapped to reversed [0, w]), `_ProjectionParams.x` = -1, reversed
  `_ZBufferParams`, `unity_CameraProjection` OpenGL-style. The vertex wrapper sets `clip.y *= -vivify_frame.y`: the
  main pass (`vivify_frame.y` 1) gets an upright image, the Blit chain (-1, GL-oriented textures) keeps the flip;
  `SV_Position` in the pixel stage is the render texture's pixel position (y from the bottom on the main pass), `.w`
  clip w. Depth needs no remap.
- **Shader path** (scene.rs): per pass the Windows variant pair (vertex and pixel picked separately by Unity's rule)
  translated; a failure takes the Android program of the same pass (`stats.glsl_fallbacks`, logged "GLSL program
  (DXBC failed)"); the Android bundle is decoded on the first such need. `Request.shaders` "glsl" / "dxbc" forces one
  path (bsr-shot / bsr-native `--vivify-shaders`; bsr-shot `--vivify-ab` compares the paths per shader). Pack version 2.
- **Fill plans** (engine vivify.rs): at a draw's creation each uniform member is resolved to its source (an object /
  camera matrix, a frame vector, a material slot: the static value, the SetMaterialProperty / SetGlobalProperty keys
  evaluated once per frame, the shader default) and the static part is written into a template; per frame the
  template is copied into the draw's region of a shared uniform arena (1 MB chunks, 256-aligned regions bound as
  buffer ranges), the frame / object / event members written over it, then the renderer's animated values (Animator,
  MaterialPropertyBlock) by name; one `write_buffer` per chunk. Blocks without object or material members (D3D's
  UnityPerCamera, UnityPerFrame, UnityLighting ...) are one shared region filled once per frame. Property events are
  looked up per (target, property) through `VivifyShow::writers` / `value_in` (newest first, bounded by the longest
  duration). Pipelines are resolved per draw once (consecutive draws skip re-setting the pipeline and geometry).
- **Particles**: vivify/particles/ uploads the frame's records (64 bytes per particle, sorted by distance on the
  CPU where the renderer sorts) and a compute pass writes the vertices and indices the material passes draw; its
  pipelines are primed with the load's (async_pipelines.rs now wraps createComputePipeline too).
- **Undrawable prefabs**: an AssignObjectPrefab prefab whose renderers' materials have no converted pass is left out
  of the skins (its assignments act as the default model), logged with the materials' problems.

## 14. Prefab tracks, GrabPass, skinning, saber trails, geometry programs (Vivify 5)

- **Prefab tracks** (bsr_game::vivify::prefab_root, engine `VivifyRenderer::set_tracks` after the objects' update):
  Vivify's InstantiatePrefab.Callback applies the event's TransformData (`localPosition` / `localRotation` win over
  `position` / `rotation`: the engine had it the other way round), joins the instance to its tracks
  (Track.AddGameObject: a ParentObject that AssignTrackParent made for one of them adopts it) and adds Heck's
  TransformController, which writes each frame `localScale`, `localRotation ?? rotation`, `localPosition ?? position`
  from the tracks (several tracks: scales and rotations multiplied, positions summed; a property no track has keeps
  the transform's value). The values come from the level's Heck through the same TrackFrame the notes read (base
  providers included). Adopted: the hand-over pose is the parent's world pose at the spawn when the AssignTrackParent
  fired first, else the parent's creation pose (worldPositionStays: the child's world pose kept under it); the local
  pose is the controller's last write (the newest of the attach time and the tracks' last updates) under the parent's
  world matrix of now. Heck exists when Noodle or Chroma runs (all survey maps with prefab tracks require Noodle).
- **GrabPass** (pack `MaterialEntry.grabs`: per GrabPass the pass it precedes and its texture name): frame-sized
  `Rgba8UnormSrgb` screen textures (the scene's format), filled by a flip draw from the scene target (bottom-up, as
  Unity's D3D render textures) between parts of the main pass: the renderer splits its main pass at the environment's
  own grab and at every Vivify grab point (`grab_points`: render queue, draw position, slot); a named GrabPass grabs
  once per frame at the first draw using it, an unnamed one (`_GrabTexture`) before each draw using it. Programs find
  the textures by name (clamped) and `<name>_TexelSize`; draws sampling one are rebuilt when the frame size changes.
- **Noodle's cutout**: Heck's NoodleExtensions CutoutEffectPatches skip `SetCutout` of a value equal to the current
  one (0 at the start) and CutoutAnimateEffect.Start, so with Noodle an object whose cutout stays 0 never gets
  `_Cutout` / `_CutoutTexOffset` into its MaterialPropertyBlock and the prefab material's own values apply (43a1f's
  glass notes). The engine leaves both out in that case (`ObjectSkins::cutout_unset`).
- **SkinnedMeshRenderers** (vivify/skinning.rs; pack `Renderer.skinned` / `Mesh.skin`, Vivify 6): bone i's matrix
  `W(root)⁻¹ · W(bones[i]) · bind[i]` from the animated node tree, linear blend skinning of the mesh's 4 influences in
  one compute pass per frame into a shared vertex buffer (a binary search over the frame's slots), drawn with
  object-to-world = `W(root)`. Humanoid (muscle) clips are not evaluated: their bones stay in the bind pose (47172).
- **Saber trailAsset** (Vivify's FollowedSaberTrail): the map's trail material on the saber trail mesh of
  bsr_game::saber_trail (`SaberTrails::frame_params`: duration default 0.4 s, sampling frequency 50, granularity 60,
  the white section `min(0.1, duration)`, the blade from `trailBottomPos` to `trailTopPos` along the saber), drawn as
  a Vivify draw (`SkinnedTrail`); the game's own trail is hidden for that hand.
- **Geometry programs** (dxbc::convert_dxbc_geometry; pack `Reflection.geometry`): triangle input, triangle-strip
  output, up to 64 vertices. One vertex module pulls the mesh's vertices and indices from storage (bindings 90 / 91),
  runs the vertex program on the triangle's 3 corners, then the geometry program (`emit` / `cut` recorded); output
  vertex `vid` is triangle `k` corner `c` of the emitted strips (D3D's odd-triangle order), a missing triangle
  degenerate. Drawn as `count / 3 × 3 (max - 2)` vertices without vertex buffers (the instance index carries the
  submesh's base vertex). Hull / domain (tessellation: the two grass shaders) and point / line input stay refused.
- **DXBC**: `switch` / `case` / `default` / `endswitch` as WGSL's switch (shared labels merged, a missing default
  added, fallthrough refused) and indexable temps (`x#[n]`: function-scope arrays).
- **A program the device rejects**: shader modules and render pipelines are created inside out-of-memory / validation /
  internal error scopes; natively (popped at once) a failure drops that pipeline, its draws are skipped and the load
  log names the shader and the compiler's error (43999's PostProcessing/VolumetricFog under FXC: "error X3511: unable
  to unroll loop": an implicit-derivative sample in a loop with a per-pixel break); in the browser a rejected
  asynchronous compile drops the pipeline before its synchronous creation (an invalid pipeline invalidates the frame's
  command buffer). The rest of the map draws.
- **The MainEffect's alpha** (Hidden/MainEffect pass 0 writes `o0.w = _MainTex.a`: the scene's bloom mask passes
  through): a Blit after the MainEffect reads it (512ea's Custom/Blur after beat 584: `lerp(x, 1, average alpha)`). The
  composite keeps the scene's alpha when a Blit chain reads it (a uniform flag: maps without Blits unchanged) and the
  chain's last flip writes alpha 1 into the frame.
- Not yet: cameras (SetCameraProperty depthTextureMode, prefab cameras, CreateCamera / CreateScreenTexture, Blit
  sources / destinations), point / spot lights and shadows, reflection probes, Animator transitions / parameters /
  SetAnimatorProperty, humanoid clips, material textures / keywords set by events, tessellation.

## 15. Survey, crunch, text, particles, RenderTextures and video (Vivify 6)

- **Usage survey**: the 25 most-played Vivify maps (BeatLeader plays over `mapRequirements=256`), a census per map
  (bsr-vivify examples/survey.rs: conversion stats, classes, components, the events' prefabs with on-screen seconds).
  What is left, by maps: prefab tracks 22 (Vivify 5 since), particles beyond the port 14, GrabPass 13 (Vivify 5),
  cameras, saber trail assets 7 (Vivify 5), skinned 5 (Vivify 5), TextMeshPro 5, crunch 5, geometry programs 5 (Vivify
  5), lights, Animator transitions, BC6H 3, reflection probes, event textures, VideoPlayer 1.
- **Crunch** (crunch.rs, Unity's crunch fork, zlib notice in the file): formats 28 / 29 to BC1 / BC3 blocks; 103
  textures of 5 maps decode with every level stream read to its end (tests/content.rs, ignored, a local corpus).
- **TextMeshPro** (text.rs): TMP_FontAsset 1.1.0, the world-space layout (size, spacing, kerning, wrapping, alignment,
  rich-text font-weight / color / i / b / br) baked into a mesh with the SDF material's inputs (renderer kind "text").
  Beat Saber 1.42.1+ throws in TMPro.MaterialReference..ctor for a bundle's TMP text (Vivify PR #43): ported as one
  gate, pack::TMP_TEXT_FAILS_FROM / text_drawn (the replay's version; unknown: drawn; bsr-shot: the capture's run).
  1.41.x / 1.42.0 untested (no sampled replay). The layout itself has no game reference (1.44.1 draws none).
- **2021 shader parameters** (shader.rs params_2021: m_PlayerSubPrograms, the parameter blobs, m_CommonParameters).
- **Two-step conversion** (convert.rs begin / finish; vivify-worker.js asks the page for the Android bundle only when a
  Windows program fails).
- **Particles**. Late activation: a system whose node or a parent an Animator switches on after the spawn plays from that
  switch (pack::activation), as Vivify song-syncs only the systems active at the spawn; open: the probe dump of
  p6-viv-512ea-late has End/Lines and End/Debris (curves on their own nodes) still running across their switch while
  End/SkyboxIntro's system (curve on its parent) restarted, as the rule says. TrailModule (bsr-particles trail.rs,
  opt-in set_trails; vivify/particles/ mode 6): a PerParticle trail is the particle's own path (Sim::state at 13
  evenly spaced earlier ages over the trail's lifetime), widthOverTrail x size, Color32 x colorOverTrail x
  colorOverLifetime, textureMode; Ribbon mode through the particles newest first; camera-facing strips, clockwise in
  Unity's left-handed world; drawn with the renderer's second material. Custom vertex streams (opt-in set_stream_data:
  4 more vec4 per record): every stream after Position / Normal / Tangent / Color packed into TEXCOORD0.. in order,
  4 floats each, a stream running on into the next TEXCOORD, unfilled components (0, 0, 0, 1); StableRandom are
  stand-ins, Custom / Noise / rotation-speed streams 0 (none in the corpus). Safety: the cap-resolved schedule lists at
  most maxParticles of one burst instant (exact: the cap rejects the rest; 4968d's 999 999-particle bursts), and
  SCHEDULE_LIMIT / WINDOW_LIMIT bound what one system may list (the system then draws nothing; logged once).
- **RenderTextures** (Texture::render_target: {color_format, depth_bits, samples} with the asset's size, filter, wrap,
  sRGB): one GPU texture per asset in the engine's texture list, usable as a render attachment (+ a Depth24PlusStencil8
  buffer when the asset has depth) for the cameras to come, sampled by materials like any texture; it starts
  transparent black.
- **VideoPlayer** (PackTables::videos, Node::video; bsr-engine vivify_video.rs): the clip's bytes (the bundle's
  `.resource` stream: decoding the bundle to its end only for a map whose events show a video, 43a4a +1.9-2.3 s in the
  page's worker) ride in the pack. Vivify's VideoPlayerSyncController plays a playOnAwake player at `songTime -
  startTime` at the song's rate (resync past 0.2 s); vivify_video::frames lists per frame which clip shows in which
  RenderTexture at which time; site/src/app/vivify.js plays the clip in a muted video element (paused on the exact frame while
  the replay is held) and copies its frames in (Player.vivify_video_frame: copyExternalImageToTexture, rows flipped).
  An sRGB clip's frames land linearized (game capture: the screens show the sRGB decode of the clip's values), so such a
  RenderTexture is kept in an sRGB format; a clip of another size fills it (the page sizes the texture to the clip;
  the aspect modes are not reproduced). Natively there is no decoder: a VideoPlayer's RenderTexture is not made and the
  materials sample their default texture, as before RenderTextures were converted (4d482's colour-keyed screen: the
  white default 1.86 vs a black RenderTexture 10.74 mean |d|, the game showing the keyed clip over the light scene).
  Not drawn: the camera-plane / MaterialOverride / API-only modes, URL sources, the clip's audio.

## 16. Camera depth, Blit chains, screen textures, event textures and keywords, vertex lights (Vivify 7)

- **`_CameraDepthTexture`**: the game renders the camera depth texture anyway (the harness probe's ReplayerViewCamera:
  `depthTextureMode Depth`, the base game's DepthTextureController), so SetCameraProperty `depthTextureMode` changes
  nothing visible there; what was missing is the texture itself (programs sampled black = far). Unity draws it with the
  opaque renderers' (queue <= 2500) ShadowCaster passes, SHADOWS_DEPTH on and the shadow bias zero. The converter keeps
  per material a `caster` (pack MaterialEntry::caster): the shader's own ShadowCaster pass (its SHADOWS_DEPTH variant,
  DXBC), or the built-in VertexLit caster for `UsePass "Legacy Shaders/VertexLit/SHADOWCASTER"` and a built-in
  `Fallback` (VertexLit, Diffuse, Standard ...: scene::builtin_fallback_casts; one hand-written program,
  scene::BUILTIN_CASTER_WGSL, `UNITY_MATRIX_VP · unity_ObjectToWorld · position`); `Fallback Off`, transparent queues
  and disabled ShadowCaster passes cast nothing. The engine adds a caster draw per drawn renderer for a pack whose
  programs sample the texture, draws them into the renderer's own depth pass (renderer.rs `soft depth`: the
  environment's casters and the beatmap objects' already), runs that pass whenever a shown draw or an active Blit
  samples `_CameraDepthTexture` / `_LastCameraDepthTexture`, then copies it (reversed-Z Depth32Float, Unity's D3D11 depth
  is reversed too) into an R32Float texture with rows bottom-up (a D3D render texture, as the GrabPass textures), bound
  unfilterable; every sampler an instruction pairs with it is bound non-filtering (pack Reflection::sampled: DXBC
  `sample` operands). `_ZBufferParams` was already the reversed one of the same projection. Not done:
  `_CameraDepthNormalsTexture` (43999 from beat 364), a CreateCamera's `depthTexture`.
- **Blit chains** (PostProcessingController.RenderImage): BeforeMainEffect (on the resolved scene, alpha = the bloom mask,
  before the MainEffect) and AfterMainEffect, each Blit with its source and destinations: `_Main` -> `_Main` runs the
  material (no material: nothing), into a CreateScreenTexture texture the material or a plain copy (the image
  unchanged), from a texture into `_Main` the image replaced, a texture into itself through a scratch copy; a material's
  passes all draw into the destination with `_MainTex` = the source (Graphics.Blit pass -1); `_MainTex_TexelSize` the
  source's, the screen the destination's. The other orders (BeforeOpaque ... AfterAlpha) are not drawn (none in the
  25 maps).
- **CreateScreenTexture** (pack-less: bsr-game VivifyShow::screen_textures, DestroyObject by id, a second live id lost):
  frame size / ratio (or `width` / `height`), the camera's format (8-bit sRGB) unless `colorFormat` (R8, half formats;
  the 32-bit float ones as half: WebGPU core cannot filter them), Point / Bilinear; kept across frames, global by name
  for the shaders, `<id>_TexelSize`. **Captures**: a texture keeps what the frame of its last write left (43a4a's
  `_Old1..4`: one-frame Blits of the scene that Hidden/Old flashes later); after a seek, or for a render at an arbitrary
  time, `VivifyRenderer::pending_capture(t)` names the frame to draw first (the last one-frame Blit into a texture a
  program samples, the last frame of a longer one), drawn by the host (bsr-web `vivify_captures`, bsr-shot) at that song
  time from the viewer's current camera into an offscreen target, oldest first (what that camera would have written in
  play; the game's own capture camera in p7-viv-43a4a, the harness's desktop camera, is neither the head's pose nor the
  shot's, so the comparison cannot settle the pose); bsr-native (one frame) does not.
- **SetMaterialProperty `Texture`** (Material.SetTexture on the asset; a Blit's properties too): the request names the
  textures (pack `texture_names`, Texture2D / RenderTexture / Cubemap), the engine rebinds the draws of a material whose
  texture changed (VivifyRenderer::update_textures). 43999's wingdings overlay (BeforeMainEffect, `_OverlayTex`
  wings1..13) shows the game's text now; 43a4b's cat flipbook and 43a24's memory panel (RenderTextures no camera fills
  yet) use the same path.
- **Keywords** (SetMaterialProperty `Keyword`, Vivify SetKeyword: on at >= 1; and the engine's VERTEXLIGHT_ON): the
  converter writes a program per combination of the switchable keywords a pass varies on (pack PassEntry::variants,
  MaterialEntry::switches; at most 4 per pass, dropped when every combination picks one program), the engine makes a
  draw per program and shows the one the material's state picks each frame (an event's last value, else the saved
  state). 43a1f's 6 events: VOID / FLICKER on its portal notes only before beat 112.5, when the first of them arrive.
- **Vertex lights**: Beat Saber's quality level ("Default", the only one: globalgamemanagers, read with scratch
  quality_scan.py) has `pixelLightCount 0`, so a map's point / spot lights are ForwardBase vertex lights
  (Shade4PointLights: unity_4LightPosX0 / Y0 / Z0, unity_4LightAtten0 = 25 / range², unity_LightColor[0..3] linear
  colour x intensity, VERTEXLIGHT_ON) unless a SetRenderingSettings raises the count (43999: 4 until beat 48) or a light
  is ForcePixel: those would be ForwardAdd passes (not drawn). Four brightest, scene-wide (Unity picks per object;
  lights beyond four go to the SH: not done). VERTEXLIGHT_ON variants only for a conversion whose requested prefabs
  hold a point / spot light.
- **Main camera culling** (SetCameraProperty `culling` on `_Main`, CullingCameraController): the notes and the prefab
  instances of the tracks are left out (a whitelist draws only them); a CreateCamera that draws them into a texture is
  not done (43999's NotesOne / Notes cameras, 43a4a's notewigcam, 43a47's arrows / notes cameras).
- **SetRenderingSettings** beyond the flat ambient: `fog: 0` (43a1f) turns Unity's fog off, which the viewer never
  draws; `sun` and `skybox` are names now (they made the whole event fail to parse: 44f7c's `ambientIntensity` / `sun`
  and its quality settings were lost); `sun` and `ambientIntensity` change nothing without the game's ambient source
  (a skybox ambient probe), which is not known (44f7c's dark road and black arch: ambient and shadows); trilight not
  done for the same reason.
- **Page crash**: the panic hook (bsr-web install_panic_hook) leaves the message in `globalThis.__bsrPanic`; site/src/app/main.js
  shows it in the error box with Reload (at the replay's time) and, on a Vivify map, "Play on without Vivify"
  (`?vivify=0`: the map's Vivify content not loaded).
- **Load time** (the programs and pipelines this section adds): a converted program whose two modules and reflection
  repeat an earlier one's is that program (scene.rs `push_program`: keyword combinations that compile to the same code,
  copies of a shader under other names; 512ea 166 -> 89 programs, 4.2 -> 2.2 MB of WGSL); an instance gets the
  VERTEXLIGHT_ON combinations only while a point / spot light can shine in its lifetime, and the ones without it only
  while no light surely shines all of it (an enabled Auto / ForceVertex light, no pixelLightCount event, its node and
  ancestors active at rest and no clip toggling them; `vertex_light_reachable`; 44f7c's main.prefab: 63 -> 20
  pipelines). Pooled AssignObjectPrefab lights (512ea's saber) count as possible, never sure (the viewer can hide the
  sabers). The pipeline compiles' cost follows the unique sources (the backends compile a repeated source once): the
  Poiyomi Toon / Pro programs dominate (512ea's two largest, 184 KB of WGSL, 1.5-1.8 s each natively), and their
  VERTEXLIGHT_ON programs are ~50 % larger. The load report (`vivify load:`) carries pipelines and prime ms by kind,
  the WGSL by kind (repeats, unused), the variant keys, the vertex-light verdicts and the slowest compiles. Left: start
  on the first frame's pipelines (Firefox compiles one at a time: Progress.md "Vivify 7").
- Not done (designs in Progress.md "Vivify 7"): prefab Cameras into RenderTextures and CreateCamera, ForwardAdd and
  shadows, reflection probes and the default reflection, point-input geometry programs, tessellation.

## 17. Animator state machines, humanoid clips, particles, load time (Vivify 8)

- **State machines** (bsr_vivify::animator, always compiled; pack `AnimatorController::params`, `AnimatorState::transitions /
  speed_param`, `AnimatorLayer::any_state`, `AnimatorTransition`, `AnimatorCondition`, `AnimatorParameter`): the converter (anim.rs) reads each controller's
  parameters (m_Values: name hash = CRC-32 of the name, type 1 Float / 3 Int / 4 Bool / 9 Trigger, the default from
  m_DefaultValues), every state's and the Any State's transitions (destination, duration, offset, exit time,
  has-exit-time, fixed duration, interruption source, can-transition-to-self, conditions) with the exit / entry
  selector states (ids from 30000) followed to the state they enter, and each state's speed parameter. The engine plans
  each Animator once per instance (`Plan::new`, vivify/anim/ `plan_animators`): an event-driven simulation over the
  instance's life (parameter writes, exact exit-time crossings, fade ends) into segments; per frame `Plan::motions` is a
  binary search. Rules (Unity's manual: transitions, exit time, any state, parameters; what the corpus uses): a layer
  starts in its default state at normalized time 0; a state advances by `dt x speed x its speed parameter / clip
  length` (1 s for an empty state); the Any State's transitions are checked first, then the state's in order; an exit
  time below 1 fires at that fraction of every loop, from 1 on once; a fired transition resets the triggers its
  conditions read; a transition cross-fades the source (still playing) into the destination (from its offset) over its
  duration (seconds, or a fraction of the source's length), no other transition being checked meanwhile (interruption
  source None: the corpus's only one; others logged). A cross-fade mixes the two motions' full poses (Write Defaults: a
  property only one clip animates fades from / to its default: the rest pose, the serialized activity, the material's
  own value, the slot's own material; rotations as sign-aligned normalized sums; activity by its weighted share, slots
  from the heavier motion).
- **SetAnimatorProperty** (bsr-game vivify.rs `AnimatorEvent`, `VivifyShow::animator_writes`): on the instance the id
  names at the event's time (PrefabManager.TryGetPrefab: from its spawn to its DestroyObject); a constant sets the value
  (Convert.ToSingle / a bool), a point definition with a duration runs the coroutine `Interpolate(Easing(elapsed /
  duration))` once per frame (sampled every 1/90 s; it stops without writing its end, taken as the end), a Bool's
  value is `>= 1`, a Trigger's value defaults to true (false = ResetTrigger). Vivify 1.1.0 writes Integer properties
  through SetFloat (Unity refuses the type mismatch: no effect); the intended SetInteger is modelled (upstream draft in
  Progress.md "Vivify 8").
- **Animator-driven ParticleSystem curves**: the bindings of class 198 resolve to the property names by the CRC-32 rule
  (`AnimTarget::Particle`: 43a4b's dan_p `ForceModule.x / y / z.scalar`, 43999's smoke `EmissionModule.rateOverTime
  .scalar`). The rate curve becomes the system's emission gate (sampled every 1/30 s over the instance's life, mixed
  with the system's own rate during a fade; on while at least half its own rate); force curves are not applied.
- **Humanoid clips** (bsr_vivify::humanoid, always compiled; pack `Avatar`, `AvatarNode`, `MuscleAxes`, `AnimTarget::Human`):
  a humanoid clip's bindings are class 95 / customType 8, attribute = the index in the human layout (7-9 RootT, 10-13
  RootQ, 14-41 the IK goals, 42-136 the 95 muscles in HumanTrait.MuscleName's order). The Avatar (m_Avatar.m_Human)
  gives the human skeleton (its nodes' binding path hashes, parents, axes and default-pose locals), the 25 body bones in
  Mecanim's order (Hips ... UpperChest ... Jaw), the 15 finger bones per hand, the body's default transform m_RootX and
  the human scale. Which muscle drives which axis is read off the limits (a free axis has min = max = 0; Arm Down-Up
  -60..100 on z, Foot Twist on y, ...). A muscle m is the angle `m x max` (m >= 0) or `-m x min`; the three angles times
  the signs make `swing(y, z) x twist(x)` (half-angle-tangent quaternions, ZYRoll) and the bone's local rotation is
  `pre x that x post^-1`; the hips are `body x rootX^-1 x hips(default)` with body = (RootT x scale, RootQ), placed
  under their parents in the Animator's space. Muscles, RootT and goals blend linearly, RootQ sign-aligned. Not done:
  the twist distribution settings (arm / leg twist 0.5), IK goals, mirroring, root motion into the GameObject (the
  corpus clips bake it into the pose), Avatars missing Chest / Neck (44f7c's waluigi: the spine muscles go to the
  mapped bones only).
- **Particles** (bsr-particles, every new path opt-in; the environments' systems unchanged):
  - a pose history (`ParticleScene::frame_history`, `History`): the engine evaluates a node's world pose at an earlier
    song time (vivify/anim/ `node_world_at`: the instance's Animators at that time; the root under its current
    parent / track pose; only nodes an Animator moves), cached on a 1/120 s grid. World-simulation-space particles are
    placed by their system's frame at their birth; worldSpace trails of a Local-space system by the frame of each
    vertex's time; a TrailModule with dieWithParticles off keeps a dead particle's trail until it expires
    (`Sim::alive_until`); long trails get a point per minVertexDistance (up to 49, in 13-point records sharing their
    ends);
  - Death sub-emitters (`Sim::alive_death`, `ParticleScene::set_death_subemitters`): each parent's death emits the
    child's bursts once at the parent's last position (4f82e's fireworks, 43999's butterflies);
  - VelocityModule orbital / radial velocity (`Sim::orbit_at`, `ParticleScene::set_orbital`): the orbiting path's
    offset from the linear one integrated per 1/90 s step per particle and cached (prefix tables like the noise's):
    the position about the orbital center turned by the angular velocity (radians per second about x, y, z) times the
    step, pushed out by the radial velocity (512ea's end Lines). Only for a Local-space system with a local-space
    VelocityModule (the case checked against the game). Open: World-space orbits. 512ea's drop2 `Lines (1)` (World,
    inWorldSpace, 6.5 rad/s about an offset 40 units out, radial -5.67..1.58) collapsed onto its centre here (a white
    tangle at 200 / 209 s, mean 41.9 -> 47.2), while the game's particles circle 170-450 units out at 1360-1610 units
    per second (|velocity| ~ angular velocity x radius: the dump's velocity carries the orbital part). An explicit
    per-frame step (position += (velocity + w x r) dt) spirals outward by sqrt(1 + (w dt)^2) per frame, which fits
    the growth only for frame rates around 150-250 Hz (the run's rate is not recorded), and a centre that follows the
    system's current transform would also loop; neither is checked, so World-space systems move linearly as before
    (the purple arcs drop2's other World-space systems drew at 200 s went with them);
  - a late-activated system (not synced by Vivify: ParticleSystemSyncController only joins the systems active at the
    spawn) runs at its own main.simulationSpeed, a synced one at the song's rate.
- **Load** (lzma.rs `Decoder`, bundle.rs `Bundle::complete_from`): the LZMA decoder keeps its state where a prefix
  decode stopped; a map whose events show a video goes on from there to the VideoClip's `.resource` instead of decoding
  the bundle again from its start (43a4a natively: the video's decode 1703 -> 1262-1304 ms, the bytes equal to a whole
  decode; the page's `video` step 2022 -> 1578 ms in Chrome).
- **Firefox vs Chrome load** (4968d, the same page copy, two runs each): the worker's conversion is the same in both
  (1.2-1.5 s: LZMA 0.3, build 0.7-0.9, DXBC 0.4); the engine's own load steps ~0.2 s in both. The gap is the `upload`
  step's wait for the 142 asynchronous render-pipeline compiles (84 programs): Chrome 2.6-2.8 s (116-123 slices), Firefox
  7.7-8.5 s (468-517 polls of 16 ms), totals 3.8-4.2 s vs 9.2-9.7 s. Nothing of the gap is in the converter. Options (the
  renderer's side): start playing once the first frame's pipelines are ready and let the rest compile on (a draw waits
  for its pipeline), fewer pipeline variants (shared depth / caster states), smaller WGSL for the shader compiler.
- **Particle activation (open)**: Vivify adds its sync controllers at the prefab's spawn to the systems active then
  (SyncExtensions.SongSynchronize: GetComponentsInChildren, active only); SyncController.Update runs only while its
  object is active and sets `simulationSpeed = (song time - its last song time) / Time.deltaTime`. A synced system the
  prefab's Animator switches off right after the spawn thus jumps the whole switched-off span in its first frame back
  on. 512ea's End/Lines and End/Debris (serialized active, synced at the beat-0 spawn, off until 209.37) match: 211 s
  probe dumps show a steady state 1.6 s after the switch (95 of 100 / 297 of 300 particles, ages to 19.37 of 20),
  dead particles held at age = life with zero velocity (dieWithParticles off keeps them for their trails), while
  End/SkyboxIntro's system (not synced at the spawn) restarted at its 209.82 rise. The counter-example: IntroScene/Lines
  and IntroScene/Debris (the same structure: serialized active, spawned at beat 0, own m_IsActive curve 0 until 2.87)
  were empty at 3.0 s (Debris time 0.146): no jump. The rule stays "a late-activated system starts at its activation";
  the far arcs of 512ea's end (ages 10-20 s and the dead particles' trails) are therefore missing at 211-225 s, not the
  trails' shape: our End/Lines paths curve (orbital (0.15, 0.08, 0) rad/s about (50.27, 8.4, 6.59) in the system's frame,
  radial -4.02..15.1; the game's particles 3-5 s old are 15-50 degrees off their start direction; ours, estimated from
  the same parameters, ~30-40 degrees at 4 s; psys_bench's dumped Lines trail bends 25 degrees).
  (Settled by Vivify 10, section 19: neither system is synced; the End clip animates their `simulationSpeed`.)

## 18. Pipelines off the load, prefab cameras, the game's ambient (Vivify 9)

- **The first frame's pipelines gate the load** (bsr-engine vivify.rs `VivifyLoad`, async_pipelines.rs). At the end of
  the `draws` stage every pipeline key gets its first-use time from the load's song time (bsr-web passes the page's
  current frame time: 0, a `?t=` hold, a seek during the load): the draws' visibility (`draw_shows`, the frame's own
  rule with particles / skins counted as shown) is sampled at that time, every 0.25 s for 2 s, every 1 s to a minute,
  every 3 s to the show's last event and at each prefab spawn (and before the time, for seeks back; pooled
  AssignObjectPrefab instances and saber trails from their first assignment, Blits from their events); the keys are
  ordered by it. **Chrome** (Dawn compiles `createRenderPipelineAsync` on worker threads): the load waits only for the
  keys shown at its time; the rest compile from the first frame on in first-use order, four at a time (all at once
  starved the page: an 818 ms frame on 512ea; four: none), each created when its compile resolves (`pump_pipelines`,
  once per frame). **Firefox** runs every device call in turn in its GPU process, an asynchronous compile included: a
  frame's commands wait behind the compiles sent before them (512ea with the background at one compile at a time: 6.3 s
  of stalls in its first 14 s of play). There (`AsyncPipelines::serial`) the load waits for every key a frame from its
  time on can show, and the keys shown only before it or never in the sampling are made at their first frame. The
  Vivify compiles are the renderer's own (`prime_own`: not counted by an environment load's wait, their own failures and
  resolved labels, an older load's dropped by a generation count).
- **A draw shown before its pipeline exists**: its pipeline is made synchronously in that frame (`note_late`: a queued
  key leaves the queue, a compiling one's result is dropped when it comes), so a frame never draws without it: the frame
  waits for that compile in the GPU process (Chrome: the one pipeline; Firefox: behind the compiles before it). The load
  report's `background` counts them (`late`, `lateKeys` with the song time and shader). Natively there is no background:
  every pipeline is made at the first frame showing it (bsr-shot / bsr-native `--vivify-prime-all`: all during the load,
  the old behaviour, for frame-cost runs). Held frames, `?t=` loads and the shot tools draw complete frames (the load's
  gate is the frame they show; a later time takes the synchronous path).
- **Prefab cameras** (pack VERSION 5: `Node::camera` = `Camera` {enabled, target RenderTexture, clear flags,
  background, culling mask, orthographic / size, field of view, near / far, depth, viewport rect}, `Node::layer`; scene.rs
  `camera`). Each frame, before the main pass, every enabled Camera with a RenderTexture target on an active node of an
  active instance renders, in Camera.depth order, into its texture: the view of its node (position and rotation), its
  projection over the viewport rect, its clear flags (Skybox / SolidColor clear to the linear background colour, Depth
  keeps the colour, Nothing keeps both), the draws shown now whose GameObject's layer is in the culling mask (not the
  depth casters, not draws reading a frame-sized texture or the target itself, not the environment or the game's
  objects), GL-oriented like the Blit chain's textures (`vivify_frame.y = -1`, counter-clockwise fronts). Each camera is
  its own submission: the draws' uniform regions and the frame block are written for it, submitted, then the main
  camera's are written (wgpu applies a buffer write at the next submission). Pipelines per (program, state, the
  texture's formats). A depth-only RenderTexture (GraphicsFormat None with a depth buffer: 43999's ShadowTexture) gets
  only the depth (Depth32Float), copied into a half-float colour texture the materials sample (Unity's depth textures).
- **Photos after a seek** (`pending_capture`): a camera's texture keeps the frame of its last active moment. 43a24's
  157 camera prefabs (two cameras each) live to beat 310 but CamAnim (0.5 s, not looped) switches each camera's node
  off within 0.5 s of its spawn: a photo the memory panel shows from beat 262. When a material reads a camera's texture
  at `t` (a Texture event's value, an instance's own slot) and the camera does not render then, the host draws the frame
  of the camera's last active moment first (its active spans: the node's activity every 1/60 s for 2 s after the spawn,
  every 1/4 s after, changes found to 1/120 s; made once per camera on first need; vivify/anim/ `node_active_at`).
- **The game's lighting state** (game data, not guesses): the active scene of a standard level is GameCore (BGLib.AppFlow
  GameScenesManager activates the last presented scene; StandardLevelScenesTransitionSetupDataSO presents the
  environment, StandardGameplay, GameCore). GameCore's RenderSettings (maincore scene bundle, examples/rendersettings.rs):
  ambient Flat with the sky black, ambient probe zero, default reflection Skybox with no skybox (none generated), no
  custom reflection, fog off. So before any SetRenderingSettings the ambient is black and the default reflection black
  (both as drawn); an `ambientSkyColor` event alone sets the flat ambient (4f82e: before, only an `ambientMode` event did);
  Trilight (`ambientMode 1`: 43a5d) is the gradient projected on the SH bands (`trilight_sh`; Unity's exact conversion is
  not known). The quality level (globalgamemanagers) has hard shadows, 30 m, one cascade; 44f7c / 4a2b3 / 4d66f raise
  them by event and the game draws them (44f7c's captures: the palm trees' shadows on the road): not drawn here yet.

## 19. Video in Firefox, particle costs, animated simulation speed, mesh shapes (Vivify 10)

- **The video in Firefox**: Firefox 160's `GPUQueue.copyExternalImageToTexture` takes ImageBitmap, HTMLImageElement,
  HTMLCanvasElement and OffscreenCanvas sources, not an HTMLVideoElement nor a VideoFrame; wgpu's web binding unwraps
  the call's result, so the refused source panicked the page (43a4a). bsr-web `Player.vivify_video_frame(texture, source,
  width, height)` now copies on the GPUQueue itself (wgpu's `as_webgpu` handles, the call through js_sys: the browser's
  error comes back as a message) from any source. site/src/app/vivify.js copies the video element where the browser takes it
  (Chrome: on the GPU) and otherwise an ImageBitmap of the frame (`createImageBitmap`, one in flight per clip, the old
  one closed), and only when the clip has a new frame (requestVideoFrameCallback, a seek, the first data; a playing
  element whose callbacks stop copies every animation frame instead). `__bsr.vivify.video` reports the path and the
  copies' main-thread cost. A canvas (drawImage + copy) costs more in Firefox; `importExternalTexture` exists in both
  browsers (a GPU path for later: wgpu's web backend has no external textures).
- **Animated simulationSpeed (the End/Lines rule)**: a capture with the sync controllers dumped (p10-viv-512ea-sync: the
  prefabs' trees with their components, 2.0 / 2.95 / 3.4 / 209.45 / 209.9 / 211 s) shows that neither IntroScene's nor
  End's Lines / Debris got a ParticleSystemSyncController (the Animators' Update(0) switches them off before
  SongSynchronize looks for systems): both restart at their activation, as modelled. What differs is the End clip: it
  animates End/Lines' and End/Debris' own `simulationSpeed` (bindings of class 198 to the field without a module, CRC-32
  "simulationSpeed"), from 0 at the 209.37 switch up to ~50x, back to ~2 by 216 s; the integral of that curve is their
  clock (Debris 0.888 s at Animator time 209.53 vs the game's 0.99; 33.33 at 211.08 vs 33.39). Engine: the Animators'
  value of the property over the instance's life sampled at 60 Hz (`Plan::sample_property`, the cross-fades mixed, a state
  without the curve writing the serialized value), integrated into the system's speed profile (bsr-particles
  `ParticleScene::set_speed_profile` / `speed_clock`); the Animator writes after the sync controllers' Update, so its
  value also wins on a synced system. 512ea's other clips with the binding: IntroScene (Lines (2): ~39x at its 2.87
  switch, 7.7 at 4 s, 1 from 5 s), tvgimmick's "drop" (Debris (1) 1 -> 0.3, Lines 1), drop2 (Lines (1) 1 -> 2.5; a
  Particle System 0.5 -> 0 -> 0.5). Open in the intro: the game's Lines (2) clock reads 0.39 s at 2.95 and 2.46 (+5k) at
  3.4 where the integral gives 3.04 and ~15 (at 36x a 0.01 s offset is 0.36 s of clock), and its trails are curved arcs
  where ours (one trail point per frame, 1 s trail lifetime at 36x) come out as straight streaks.
- **Particle costs**: VelocityModule orbits whose angular velocity, centre and radial velocity are not curves are
  evaluated once per particle; without a radial velocity, on a constant-velocity path, the 1/90 s step map
  P' = c + R (P + d - c) sums in closed form (`orbit_closed`: R^n and a rotation geometric series; 43a1f's ending star
  field, 1000 particles of up to 8192 steps, started in one 182 ms frame natively). The noise / orbit prefix tables live
  in the particle's cache entry (no map lookups per state), are filled up to one grid step ahead by a per-particle
  phase (a burst's particles no longer all cross a 0.1 s noise step in one frame: 512ea's 5000-particle End star field
  spiked every 0.1 s), trail points compute positions only (`Sim::pos_at`), and the vertex colour's sRGB linearization
  is a 256-entry table. Each is exact except the closed form (f64 instead of the table's f32 accumulation: 1e-4 of the
  radius after 8192 steps).
- **Mesh shapes** (ShapeModule type 6; 4968d's Arrows): the converter writes the shape's mesh into the tag (`mesh`:
  positions, normals, triangle-list submeshes' triangles; assets/particles.rs `shape_mesh`), bsr-particles emits from a random vertex
  (Vertex placement), a random edge of an area-picked triangle (Edge) or an area-uniform point of one (Triangle), along
  the (interpolated) normal plus m_MeshNormalOffset, through the shape's transform (the hash's draws; Unity's spawn
  order modes are not modelled).
- **Not done** (data in Progress.md "Vivify 10"): World-space orbital velocity (512ea drop2 `Lines (1)`), collision
  sub-emitters (43999: 20 of its 23 CollisionModules collide with the World, i.e. the scene's colliders), Animator
  ForceModule curves (43a4b's dan_p, alive 176.2-197.5 s, its `danbreak` clip runs at 196.1: no capture), IK goals /
  mirroring / additive or masked layers (none in the 22 survey maps' controllers: 111 layers, 122 states, every IK pass
  off, every layer the controller's first with full masks, no mirrored state), humanoid twist distribution (no capture
  shows a difference).

## 20. Reflection probes, mirrored renderers, the geometry pre-pass, variant picks (Vivify 11)

- **Reflection probes** (pack VERSION 6: `Node::probe` / `ReflectionProbe`, class 215): a Realtime probe renders, while live
  (QualitySettings.realtimeReflectionProbes on: the game's own "Default" quality has it off, maps turn it on), six
  90-degree faces of the Vivify draws in its culling mask into an HDR (Rgba16Float) or 8-bit cube (EveryFrame each frame,
  OnAwake once), one submission, per (draw, face) own uniform regions; a Skybox clear with a RenderSettings.skybox
  material draws it on a sphere first, else the background colour. A Custom probe binds its cubemap. Each renderer
  binds the probe of highest Importance whose box holds it (the smaller box on ties); `unity_SpecCube0_BoxMin.w` = 1.
  Not drawn into probes: the environment, the game's objects; one mip.
- **Negative scale**: an odd-negative-determinant object matrix reverses the winding (the pipeline key's mirror bit).
- **Uniform values**: `unity_OcclusionMaskSelector` (1, 0, 0, 0) (the realtime light's baked-occlusion term),
  `<texture>_HDR` (1, 1, 0, 0) for plain textures.
- **Geometry programs** (pack VERSION 7): a compute pre-pass per draw (`Program::compute`, `GeometryProgram`): one invocation
  per input primitive (points, lines or triangles) runs the vertex program and the geometry program once and records the
  emits; the draw's vertex module reads the record of its output vertex. The main pass's pre-pass is the frame
  encoder's first pass (renderer.rs hook `encode_geometry`), cameras and probe faces run their own. Record memory per
  draw: primitives x (1 + max vertices x (1 + 4 x stored registers)) x 4 bytes (43999's end: 140 MB). A geometry pass in
  a Blit is not drawn.
- **Variant pick**: a keyword every variant of a stage has counts as enabled (43a5d's LCD shader: `_ALTHEMECOLOR_OFF`).
- **Pipelines**: camera / probe keys in the load's keys; after a seek the page holds its last frame while the new
  time's pipelines compile asynchronously (5 s cap).
- **Not done** (data in Progress.md "Vivify 11, part 2"): directional shadows (the game's quality has hard shadows,
  one cascade, 30 m), ForwardAdd (43999 sets pixelLightCount 4 before beat 48), Trilight, CreateCamera, the rest of
  43a5d's screens (camera textures without the environment), tessellation.

## 21. Directional shadows, Vivify-controlled settings, ForwardAdd, Trilight (Vivify 12)

- **Directional shadows** (pack VERSION 8: Light shadow settings, Renderer cast / receive; bsr-engine
  vivify/shadows/). The game's quality level ("Default") has hard shadows, High, Stable Fit, one cascade, 30 m, near
  plane offset 1, two-cascade split 0.4582; maps raise them by SetRenderingSettings (now modelled). From the 1.44.1
  UnityPlayer.dll (public PDB): the map size `NextPowerOfTwo(int(max(w, h) x 3.8)) >> (3 - shadowResolution)`, at most
  4096 (a custom resolution: its power of two); the atlas: 1 cascade one tile, 2 side by side (size x size/2), 4 a 2 x 2
  grid, tiles of 2 / 4 cascades scissored one texel in; `unity_LightShadowBias = (-bias x the GPU projection's m22, 1,
  normalBias x the cascade's texel size, 0)`; `_LightShadowData = (1 - strength, far / D, 1 / (0.2 D), 1 - D / (0.2 D))`
  (the shadow fades over the last fifth of the distance), `unity_ShadowFadeCenterAndType` (camera, 1). Each frame the
  main light's casters (ShadowCaster programs of renderers casting: On, TwoSided with culling off, ShadowsOnly) draw
  each cascade's tile of a 16-bit map (Stable Fit: a bounding sphere per split of [near, D], centred, snapped to
  texels, the light's rotation as its axes); the screen-space collect (from the camera depth texture: world position,
  the first split sphere holding it, one bilinear comparison tap, lerp(1 - strength, 1, s)) writes `_ShadowMapTexture`;
  receivers draw their SHADOWS_SCREEN variants (an engine switch, cleared per renderer without receiveShadows). The
  casters' programs undo Unity's render-texture flip (`vivify_frame.y` = 1): the map is upright, the collect reads v =
  0.5 + 0.5 clip.y. Not done: soft shadows' PCF (drawn hard), Close Fit (drawn as Stable Fit), transparent casters,
  the prefab cameras' and probes' own collect (they sample the main view's mask), the environment and game objects as
  casters.
- **Vivify-controlled settings**: a map whose AssignObjectPrefab events set the saber trails draws them and the saber's
  own trail (per its list) at the game's length and width whatever the viewer's trail style, length, width or tip
  trail (trail type None still hides every trail); `Player.vivify_controlled()` = {trails, sabers, notes, settings}
  for the page's map-settings layer (saber prefabs: the saber width does not apply to them; note prefabs: the Notes
  tab's size and highlights do not apply to them).
- **ForwardAdd** (pack VERSION 9: `MaterialEntry::add`, `Request::pixel_lights`; gated off by `FORWARD_ADD`): the
  first ForwardAdd pass as its POINT variant, an add draw per renderer slot after its base passes, drawn additively
  once per per-pixel point light reaching the renderer (the lights vertex_lights_at splits off as per pixel; the
  light's range sphere against the mesh's bounding sphere) with `_WorldSpaceLightPos0` (pos, 1), `_LightColor0`,
  `unity_WorldToLight` (scaled by 1 / range) and `_LightTexture0` = Unity's "UnityAttenuation" read from the DLL:
  1024 x 1, R16, bilinear, clamped, texel i = round(65535 f(i/1024)), f(s) = 1/(1 + 25 s) faded linearly to 0 over s in
  [0.64, 1]. Open: on 43999 the add draws are lit and drawn but the frame does not change (Progress.md "Vivify 12 ...
  HANDOFF").
- **Trilight** (found, to apply): with `m_UseRadianceAmbientProbe` false (GameCore's), Unity projects a cubemap of 2 x 2
  float texels per face (sides the equator, +Y the sky, -Y the ground, linear) on SH L2 (texel weight 4 / (1 + u^2 +
  v^2)^1.5, normalized to 4 pi). For ShadeSH9 (irradiance / pi): `c0 = (S + G + 4Q)/6 - (5/96)(S + G - 2Q)`, `c1 =
  (S - G) / (3 sqrt(1.5))` (times n.y), `c2 = (15/96)(S + G - 2Q)` (times n.y^2), packed as `trilight_sh` already does.
- **Not done**: CreateCamera, 43a5d's camera textures, unity_OrthoParams for orthographic prefab cameras,
  tessellation; Mapping Extensions is ME 1's.

## 22. Unity 2021 parameters, ForwardAdd on, Trilight applied, CreateCamera (Vivify 13)

- **Unity 2021.2+ parameters** (shader.rs `params_2021`): a subprogram's parameters are the variant's blob entry plus
  the stage's m_CommonParameters. The common parameters hold the members every variant shares, but a constant buffer
  whose slot differs between variants is bound only by each variant's entry; its members are merged by name into the
  entry's buffer (dxbc.rs `unbound_cbuffers_2019`). Before, they were dropped: 43999's GeneratedRebirth drew with a zero
  `unity_ObjectToWorld` (the sculpture collapsed to a point) and zero `_WorldSpaceLightPos0` /
  `unity_OcclusionMaskSelector`. Of the 22 survey bundles only 43999 has 2021 parameters (116 variants, 6 shaders).
- **ForwardAdd** on (`FORWARD_ADD`): 43999 t8 7.99 / 5.51 -> 0.81 / 0.86. The game's light colour rule read from the
  1.44.1 globalgamemanagers: GraphicsSettings.m_LightsUseLinearIntensity false, so a light's colour is
  GammaToLinearSpace(colour x intensity) (SharedLightData::PrecalcLightColor).
- **Trilight**: section 21's projection is `trilight_sh` now (43a5d's captured moments have a near-flat gradient: no
  visible change; its brighter moments are dominated by AreaLit, not ported).
- **CreateCamera** (Vivify's SecondaryCameraController + CullingCameraController): the camera renders with the main
  camera's view and projection; a whitelist culling draws only the tracks' objects' renderers; OnRenderImage runs the
  MainEffect (`mainEffect`, default on) into its texture and blits its depth into its depth texture. Here: the objects
  renderer stages, per live camera (ObjectSkins::cameras, at most four), the notes on its whitelisted tracks (also when
  the main camera's culling hides them; not when a prefab replaces the note's renderers) and draws them with the main
  pass's pipelines into the main pass's targets before the main pass; a ScreenChain on the resolved image (the
  MainEffect, or the no-post pass with the Bloom off) writes the composite, flipped into the colour texture (output
  format, rows bottom-up); the notes' ShadowCaster depth goes into an R16Float depth texture (bottom-up, reversed Z).
  Both are bound by name; draws reading them are screen draws. A camera whose textures no shown draw or Blit step reads
  this frame is skipped (one costs about 1-2 ms of a native 1080p frame). 43999's NotesOne section (beats 47-112,
  DistortNotes over `_NotesOne` / `_NotesOne_Depth`; capture c13-viv-43999-notesone): t24 6.13 / 8.46 -> 1.49 / 2.49
  (page 11.97 / 10.51 -> 7.44 / 4.82). Not done: Vivify prefabs under layer notes
  (43a47's bumble notes), cameras without a whitelist (the whole scene), clearFlags Depth / Nothing (cleared), the
  bloom pre-pass of the secondary camera.
- **Prefab cameras**: `unity_OrthoParams` = (size x aspect, size, 0, 1) for orthographic ones.
- **Blit keys**: one per target format the events write (a CreateScreenTexture destination's own format), in the
  load's keys and a seek's hold (43999's ColorZoom into the R8 `_ColorMaskBuffer` compiled synchronously before).
- **Geometry record buffers** of an instance inactive for 2 s of song time are released (the draw regrouped without
  them) and made again at its next shown frame: 43999 at t154 139.7 MB -> 2.4 MB.

## 23. Tessellation, the VertexLit camera path (Vivify 14)

- **Tessellation** (pack VERSION 10: `GeometryProgram::tess`; bsr-vivify tess.rs, dxbc/tess.rs): a program with hull + domain
  (+ geometry) programs runs as a compute pre-pass with three entry points per draw: `count` (per patch: the vertex
  program on its control points pulled from the mesh, the hull's control-point phase per output control point, or the
  control points passed through, its fork / join phases per instance into the patch constants, the factors read by
  their system values, the triangle count; the hull's outputs saved), `scan` (one workgroup: each patch's first slot,
  the total, the slots drawn), `emit` (per patch: the tessellator's triangles, the domain program at the three corners,
  the geometry program on them; a point-input geometry program gets the triangle's first vertex; without one the
  domain outputs are the record). The draw reads a record per slot like a geometry program's.
- **The tessellator** (triangle domain), from Microsoft's Direct3D 11.3 Functional Specification chapter 11 (text only):
  a patch with an edge factor <= 0 or NaN is culled; HS MaxTessFactor, then the partitioning's range (integer / pow2
  [1, 64] rounded up, fractional odd [1, 63], even [2, 64]); 16-bit fixed point; n - 2 segments of 1/f and two short
  ones mirrored, placed by the "ruler function" (the epoch's vertices split from the outside in; fractional odd at one
  segment splits at the corner); positions quantized per half and mirrored as 1 - x. The triangle: concentric rings of
  n - 2r segments per side (ring r on the medians at 2 t_r toward the centre, its points at the inside partition), a
  frame stitching each edge to the outer ring (merged by position, compared by exact cross products), a centre point or
  triangle. **Leading vertex** (implementation-defined in the spec): the inner-ring point of each stitch triangle,
  measured against the game (43a4b's grass crop 17.91 / 14.70 / 5.01 for the three rotations); 43a25's point-input
  grass confirms it. Chosen, not specified: the inner rings' placement, an inside factor of one segment raised to the
  smallest interior when an edge has more (spec 11.7.11.3's pseudocode is a listing, not read).
- **Buffers**: per draw a header (first index, patches, base vertex, capacity, drawn, needed), the counts, offsets,
  saved hull outputs and the records; sized at the draw's first frame by a count + scan and a 32-byte readback
  (natively waited for; in the browser through the GPUBuffer's own `mapAsync`: wgpu 30's web map callback never came
  back in the page), grown by a quarter when a frame needs more (a copy after the main pre-pass, mapped at the next
  frame). Past the device's storage binding size a draw keeps what fits. The three entry pipelines have their own
  labels (the page's priming shim matches compiles by label).
- **Cost / memory**: 43a4b t47 +2.5-3 ms native (51 field draws, 518 000 blades), t250 +4 ms for an off-screen
  41 088-patch field (170 MB of records); 43a25 +0.5-1 ms. Open: a draw-time evaluation (no records) or a per-patch cull.
- **VertexLit cameras** (pack VERSION 11: `MaterialEntry::vertex_lit`, `Camera::rendering_path`): Unity's legacy
  VertexLit rendering path draws a material's LightMode "Vertex" passes (and the passes without a LightMode); the
  converter keeps the "Vertex" passes apart, a prefab camera with m_RenderingPath 0 draws only them, every other pass
  never does. 43a5d's AreaLit "LightMeshCam" (layer 1 into the 32 x 32 "LightMesh", GraphicsFormat 52 drawn as
  Rgba16Float) now draws LightMeshClear's seven passes and the light meshes' geometry-program "Mesh" passes; the
  AreaLit/Standard floor that reads it (`ld`) is still black: open (Progress.md "Vivify 14"). (Lit since Vivify 15:
  section 24.)

## 24. AreaLit's light texture, particle meshes and forces, the video's GPU path (Vivify 15)

- **`ld` texel offsets** (dxbc.rs `load`): an `ld` with an immediate offset (aoffimmi: the extended opcode's u / v / w)
  reads the address plus the offset (D3D11 applies it before the range check). 43a5d's AreaLit reads a light's six texels
  at offsets 0..5 of its row; only AreaLit uses it among the 22 surveyed bundles (`dxbc grep "ld aoffimmi"`).
- **Material values every program reads** (scene.rs `trim_properties`): the passes' programs, their keyword variants,
  the depth caster, the ForwardAdd pass and the VertexLit "Vertex" passes all count when unread values are dropped (the
  light meshes' `_LightTexIndex`, `_LightTopology`, `_LightChannel`, `_Cull` were read only by the Vertex pass).
- **Animated colours**: an Animator's material colour curve is converted gamma -> linear whether or not the property is
  [HDR] (the serialized [HDR] values stay as stored). Evidence: the game's LightMesh (probe TexelDumps) holds 0.00248 for
  the clip's 0.032 at 43a5d 40 s.
- **AreaLit's light texture** (for reference; it now draws as Unity draws it): LightMeshCam (VertexLit, orthographic)
  draws LightMeshClear's seven Vertex passes (colour, depth 0, stencil 0; then six depth-only passes whose fragment depth
  is a bit of row + 1, tested Less (reversed: Greater) against 0, each setting one stencil bit: stencil = row + 1), then
  every light mesh's Mesh pass: a geometry program emitting each light polygon (up to 256 primitives) as a full-target
  quad whose first six columns hold the light (corners, uv, `_LightTexIndex`, `_LightChannel`, the colour, x `_Color`
  with `_CustomColors`), stencil Equal 1 with DecrementSaturate on pass and fail, so the n-th primitive lands in row
  n - 1. AreaLit/Standard sums the rows up to the first empty one. bsr-shot `--vivify-dump-rt <name>` prints a
  RenderTexture's texels, means and stencil.
- **Particles in side views** (vivify/particles/expander.rs `run_view`): the frame's records expanded again for an orthographic
  side view (its axes; its eye for By Distance sorting, Facing and Stretched; the view's width for the size clamp) into
  the same buffers, submitted after the main pass's and before the view's; nothing runs without a side view.
- **Built-in particle meshes**: a ParticleSystemRenderer's Mesh-mode mesh in "unity default resources" (Quad, Cube ...)
  is kept as `MeshRef::Builtin` and expanded from the built-in primitive's data (vivify.rs `builtin_mesh_data`).
- **Animator force curves**: `ForceModule.x / y / z.scalar` sampled at 60 Hz over the instance's life replace the
  module's constants as a force profile over the Animator's clock (bsr-particles `ForceProfile`: prefix integrals
  A = ∫F, B = ∫sF; a particle born at tb has the velocity A(t) - A(tb) and the displacement t (A(t) - A(tb)) -
  (B(t) - B(tb))); the system's clock zero (its activation) is the profile's origin. 43a4b's dan_p: the capture's local
  velocity -4.37 / -11.37 at 196.6 / 197.3 s (10 u/s² after the `danbreak` clip).
- **Video in Firefox**: its copyExternalImageToTexture refuses video elements; the page imports the element as an
  external texture (`GPUDevice.importExternalTexture`) and draws it into the RenderTexture's GPUTexture with its own
  pipeline (rows flipped as the copy's flipY; an sRGB target gets the sampled sRGB values decoded), validation errors
  scoped (a failure falls back to ImageBitmaps). Chrome keeps the element copy. bsr-web `vivify_video_texture(texture)`.
- **Not done** (data in Progress.md "Vivify 15"): World collisions (43999's butterflies die on the icosphere scene's
  MeshColliders and emit StarCrash: ~60 small sparkles at 140 s), World-space orbital velocity (the animated velocity
  is a rigid rotation field, the module's local angular velocity turned by the system's rotation, about an axis ~160
  units from the system; two freezes a turn apart cannot fix the integration; 512ea's drop2 and its intro's curved
  trails), 43a5d's TV-case brightness (the light data equals the game's; the OrthoCamera texture has 8 mips in the game,
  one here) and the game's notes in its TV picture (prefab cameras draw no game objects).

## 25. Prefab cameras on the game's layers, tessellation records, mirrored keys, video feedback (Vivify 16)

- **The game's layers** (BS 1.44.1 globalgamemanagers TagManager): 8 Note, 9 NoteDebris, 10 Avatar, 11 Obstacle, 12
  Saber, 13 NeonLight, 14 Environment, 17 ScreenDisplacement, 19 NonReflectedParticles, 27 DontShowInExternalMRCamera
  (also 0 Default, 4 Water, 5 UI, 28 PlayersPlace). The environments' renderers sit on 0, 4, 5, 13, 14, 19, 27, 28 (the
  exports' node extras `layer`: env `Draw::layer`); the objects: notes / arrows / glows / arcs 8, debris 9, wall frame
  11, ObstacleCore and its DepthWrite box 27, ObstacleFakeGlow 0, sabers 12, BeatEffect 13, the shockwave 17 (objects
  `unity_layer`; the viewer's headset and highlight outline: none).
- **Prefab cameras** (vivify.rs `render_camera_game`): a Camera whose culling mask holds one of `GAME_LAYERS` (those
  layers but 17: the shockwave needs the main view's grab), rendering forward into a colour RenderTexture with a Skybox /
  SolidColor clear, renders one pass with the main pass's formats and samples at its viewport's size: per main-pass
  queue segment the environment's draws on its layers (`EnvScene::encode_masked`), the objects of its layers
  (`encode_queues_layers`: no grab, the wall cores' blend stand-in), then its Vivify draws of those queues with their
  main pipelines; the renderer's `CameraLayers` (vivify.rs `GameLayers`) writes its frame slot (F_CAM / G_CAM: the
  camera's view and reversed-Z projection, eye, size, an orthographic camera's axis, the bloom fog off, a black fog
  texture and reflection). Resolved, copied into the texture's viewport rows flipped (`GAME_COPY_WGSL`), in its format.
  Its targets are released 2 s of song time after their last use. Other cameras keep section 18's path (no cost):
  43a5d's LightMeshCam, 43999's depth-only ShadowCameras, 43a24's desktop UI camera (layer 17). Not done: depth-only
  textures with game layers, Depth / Nothing clears, the VertexLit path with game layers, a mirror's reflection for a
  prefab camera (the game renders one per camera: MirrorRendererSO.RenderMirror(Camera.current)), single-sample passes
  (the game's RenderTextures are mostly MSAA 1; a 2048² texture costs ~150 MB of MSAA targets here).
- **The bloom fog outside the main camera**: BloomPrePass enables ENABLE_BLOOM_FOG in its camera's OnPreRender and
  disables it in OnPostRender (BloomFogSO.bloomFogEnabled), so prefab cameras and Vivify's secondary (CreateCamera)
  cameras (SecondaryCameraController: depth main - 1, no BloomPrePass) render without it.
- **43a5d's TV case brightness is not the mips**: the game's OrthoCamera texture (128², 8 mips, trilinear) has the same
  mean at every level, so AreaLit's sample_d lookups see the same light colour through 1 or 8 levels; what differs is the
  texture's alpha (game median 0.41, ours 0.10): AreaLit/Standard weights each light by min((4a)², 1) of its texture
  alpha and takes a weighted mean of the lights. The alpha is WaveBackground's (mean(rgb) x two material floats);
  open.
- **Tessellation records** (pack VERSION 12; dxbc/tess.rs): only the triangles whose geometry program emits three
  vertices or more take a slot: `count` runs the tessellator, the domain and the geometry program per triangle without
  storing anything when the geometry program can emit nothing (an emit inside an if / loop / switch or after a
  conditional ret: Roystan's grass returns for the blades its distance fade drops; `gs_always_emits`), else it keeps the
  tessellator's count; `emit` stores the emitting triangles in order and empties the slots it left. The scan writes the
  draw's indirect arguments (header words 8-11: vertex count = slots drawn x vertices per slot), the draw is
  `draw_indirect`. The clip volume is not tested: a count that follows the view's direction overflowed a buffer sized
  at another pose (43a4b t250 pose 2: 1071 px of blades missing in a single-frame render). 43a4b t47 records 192 -> 93
  MB (Grass_100 1 520 320 -> 670 420 slots), t250 45 -> 19 MB; 43a25 unchanged (its geometry program always emits);
  the images equal (43a4b 1 px / 4 px of 12 shots, 43a25 0 px); frame cost unchanged.
- **Mirrored keys**: the load's first-use sampling updates the draws' mirroring per sample and lists each draw's key in
  every mirroring state it shows in (kind "mirror"); 43999's libraryscene bookcase covers and shelves (26 draws, a
  negative scale from their spawn at 55.47 s) were compiled synchronously at their first frame before.
- **VertexLit camera keys**: a VertexLit camera's "Vertex" pass draws never show in the main rule, so their camera keys
  had no first use: they now count from the camera's spawn (the load's first use and a seek's hold). 43a5d's
  LightMeshCam keys (8) were compiled synchronously at the first frame: Chrome's 442-461 ms frame at 37 s is gone.
- **Tessellation in Firefox**: the `count` entry now holds the domain and geometry programs too; Firefox compiles it in
  turn: 43a4b's first frame from 45 s +0.35-0.48 s (cold 3.18 -> 3.66 s, warm 3.07 -> 3.42 s).
- **Video feedback** (vivify.rs `feedback_from`, bsr-shot): a CreateScreenTexture texture a program samples, written
  every frame by a Blit over a duration from the frame (`_Main`), holds the previous frame, which depends on every frame
  since the Blit began. 43999 132.0-143.5 s: the icosphere's skybox sphere (IcoSphere/TrippySkybox, a radial warp by
  unity_DeltaTime and a hue shift) samples `_ScreenTex`, filled by the beat-495 Blit; the boxcolorize corruption just
  before recirculates. In play the frames build it; bsr-shot now draws the frames from the Blit's start first (the
  run's frame times, at most 1200). 43999 c15 53.47 -> 46.58 (3 of 4 shots better); the game's picture keeps blocks and
  grain ours does not (open: the harness camera's poses during the history, the hash noise).

## 26. Orbital velocity as Unity steps it, AudioLink's theme colours (Vivify 17)

- **Orbital velocity** (UnityPlayer.dll 1.44.1 + its public PDB; VelocityModule::Update -> UpdateOrbitalAndRadialTpl,
  core 0x12F71E0): per particle and sub-step h, r = W2L p - offset (W2L = the system's current world -> local in World
  space, identity in Local space), r' = Ry(wy h) Rx(wx h) Rz(wz h) r (the orbital values as Euler angles,
  Quaternion.Euler's ZXY order), r'' = r' + radial h r'/|r'|, animatedVelocity += L2W3 (r'' - r) / h (÷ the speed
  modifier); SimulateParticles then moves by (v + anim) h: the step's start turned, its linear motion unturned. The
  module's inWorldSpace applies to its linear x / y / z only. Steps: deltaTime x simulationSpeed, split into
  dt / ceil(dt / maximumParticleDeltaTime) sub-steps (0xE2EB70), the remainder carried (Update1Incremental); BS 1.44.1's
  globalgamemanagers TimeManager: maximumParticleDeltaTime 0.3, maximumDeltaTime 0.3, fixed step 2822399 / 141120000 s.
- **The port** (bsr-particles sim.rs): the orbit table and its closed form follow that map (`orbit_turn`,
  `rotation_vector` for the closed form, the n moves turned by 0 .. n-1 steps); the table's step is a 90 Hz frame x the
  tag's simulationSpeed split at 0.3 s (`orbit_step`); orbits in Local and World space (a World-space particle's path
  in its system's frame at its birth: exact while the system does not move), not in Custom space, and not for a system
  whose ExternalForces module feels a field (the gate below). Validation: the recorded frames between two freezes of
  512ea drop2 (0.92 s of system time, one 0.29 s unfreeze frame = two 0.233 s sub-steps) replayed with this rule land the
  dumped particles 38 u (median) from their positions, 328-388 u with Unity's default 0.03 s step, continuous
  integration or one step per frame.
- **ParticleSystemForceField (not ported; design)**: ExternalForcesModule::Update (0x1298470) -> CacheForce
  (0x1299860: the field's matrices, lossy scale) -> ApplyForceField<shape> (0x1299B30 sphere .. 0x129F0B0; ~7 KB of
  SIMD each: per particle the field-space position, the range test start / end range x length / gravity focus, the
  direction, gravity, rotation (speed, attraction, randomness), drag curves evaluated at the particle's normalized age
  and the field's time, the vector field) adding to the stored velocity (forces integrate into `velocity`, not the
  animated one); ApplyRadialForce / ApplyDirectionalForce for WindZones. A port needs: the converter to carry
  class-330 components (m_Parameters: shape, ranges, the eight curves, multiply-drag flags; pack VERSION 13) and the
  ExternalForces module's multiplier / influence filter / mask / list; the engine to give bsr-particles the fields'
  world poses per step; bsr-particles to integrate the velocity in the orbit table's loop (position-dependent:
  per-particle stepping from birth like the orbit, cached), with the field transforms from the pose history. Users: 512ea
  drop2 (Lines (1): 1350-1580 u/s from the BlackHole field's gravity 4.2 x 1.3 within 518 u), 43a5d
  (ParticlesChannelA of tts_scene2 / tts_scene3_scenery), 43999.
- **World collisions (not ported; design)**: a CPU collision world of the prefabs' MeshColliders / Box / Sphere colliders
  (the converter keeps their meshes and transforms), a BVH over the world triangles, and per particle a first-hit search
  along its seek-pure path (the orbit table's steps: segment casts with radiusScale x size); a hit with lifetime loss 1
  kills the particle at the hit time and emits the Collision sub-emitter's bursts there (as the death sub-emitters do
  now); StarCrash's own collisions (bounce 0, dampen 0.4) slide along the surface. 43999's icosphere scene, 132-147 s:
  ~60 small StarCrash sparkles at 140 s.
- **AudioLink** (the Beat Saber mod; 43a5d requires it, 43999's AudioLinkScreen material reads it; 2 of the 25 surveyed
  maps): the mod publishes AudioLink's global `_AudioTexture`, 128 x 64 float RGBA. Dumped from the game (probe
  GlobalTextures, c17-viv-43a5d-audiolink at 40 / 100 / 130 s): row 23 x 0..3 (the theme colours) = the light scheme's
  environmentColor0, environmentColor1, environmentColor0Boost, environmentColor1Boost, linear, the same at all three
  times; rows 0-3 (the four bands' history), 22, 23 x 4.., 24-31 (filtered bands, chronotensity, VU) carry the song's
  analysis; rows 32-63 hold (0, 0, 0, 1). The engine binds a 128 x 64 Rgba16Float stand-in (vivify.rs
  `make_audio_link`) with the theme row (`audio_link_theme`, from the renderer's light scheme: load_env,
  set_color_scheme, set_vivify) and zeros elsewhere (silence) to every program reading an undeclared `_AudioTexture`.
  Readers: 43a5d WaveBackground (texel (1, 23): the TV picture, Lower Display's material slot 1 from 10.2 to 62.6 s) and
  Digital Ambience ((0, 23), (0, 28), (21, 28), (17, 31): slot 0 before 10.2 s and the t130 room). Not modelled: the
  analysis rows (a design: bands from the song's PCM the engine already decodes, per frame a ~1-2k-sample FFT into
  AudioLink's four bands with its gain / filtering, the history rows as the bands at earlier times (cached for seeks),
  chronotensity as their integrals; ~0.1-0.3 ms per frame and one 64 KB texture write; AudioLink's exact constants need
  its documentation or the mod's dumps over a few seconds).
- **The TV picture** with the theme colour: OrthoCamera's alpha median 0.098 -> 0.380 (game 0.409), rgb means 0.51 /
  0.72 / 0.86 -> 0.52 / 0.81 / 0.96 (game 0.53 / 0.82 / 0.98); WaveBackground blends One OneMinusSrcColor over the
  camera's clear colour, its alpha = mean(rgb) x _Glow x _Fade.

## 27. Force fields, trails of stepped paths, the procedural prewarm's speed modifier; collisions and mesh rotations read (Vivify 18)

- **ParticleSystemForceField** (UnityPlayer.dll 1.44.1 + its PDB; Vivify 18's scratch diag/dis-applyff*.txt):
  UpdateModulesPreSimulationIncremental runs InitialModule, ExternalForces, Rotation, Velocity (the orbit), Noise, the
  size / colour modules, Force, ClampVelocity, RotationBySpeed, CustomData, then the position step.
  ExternalForcesModule::Update(dt) returns for a multiplier scalar <= 0, culls a field whose sphere (endRange x the
  largest lossy scale) misses the system's bounds, and calls ApplyForceField<shape> with the simulation -> field matrix
  and the field -> simulation 3x3. Per particle: the multiplier (its curve at the normalized age, random
  GenerateRandom(randomSeed + 0xE37A82FB)); the shape's distance d and direction vector q: sphere |p_f| / p_f,
  hemisphere the same and outside for y < 0, cylinder |(x, 0, z)| / (x, 0, z) and outside for |y| >= length / 2, box
  max(|x|, |y|, |z|) / p_f; outside for d > end or d < start (endRange 0: never); t = max((min(d, end) - start) /
  (end - start), 0) is every curve's time; g = m_GravityCurve(t, random 0xF04DBBAB); dir = normalize(field ->
  simulation (q)); dv = -g x multiplier x dt x 30 x (d < start + gravityFocus (end - start) ? -dir : dir), into the
  stored velocity. The direction, rotation, drag and vector-field terms follow in the same function (not ported: none
  of the survey's 9 fields sets them; field.rs names them in the log).
- **The port**: Node::force_field (pack VERSION 13) and the influenceList as node indices; bsr-particles steps the
  fields' velocity in the orbit table (6 floats per step) in the game's order; ParticleScene::set_force_fields gives each
  ExternalForcesModule its fields every frame (LayerMask by the field node's layer, List by its node in the same prefab
  instance, LayerMaskAndList either); a changed set restarts the step tables, a moving field does not.
- **Trails of stepped paths**: a TrailModule trail of an orbiting / fielded particle gets a point per table step (one
  per 90 Hz game frame of the system's clock), up to 16 records (193 points): the game drops a vertex per frame. 512ea
  drop2's Lines (1) (trail lifetime 0.5 x 23 s over ~12 turns) drew zigzags with the 49 points of a length-based count.
- **The procedural prewarm's speed modifier**: a procedurally prewarmed system (DetermineSupportsProcedural: Local
  space, no blocking module, ...) moves the particles born in its prewarm by their velocities WITHOUT the
  VelocityModule's speedModifier until the Play; after it the modifier applies (Sim::prewarm_unmodified). 43a4b's starpp
  (c15-viv-43a4b-danp, 197.3 s, 0.5 s after the Play): the dumped particles of ages 4.70-4.98 sit at local z -75.4 ..
  -77.9 = -16.3 (the velocity over lifetime alone over the prewarm part) - 61.4 (0.5 s x -5 x 24.55); with the modifier
  over the whole life they were at -428 .. -462, far behind the camera.
- **World collisions (read, not ported)**: CollisionModule::Update (0xDE7170) -> WorldCollision (0xDE5120): per particle
  a ray from p - (velocity + animatedVelocity) x dt (x the speed modifier) to p, radius = size (the largest of a 3D
  size) x radiusScale, Local-space rays turned into the world, cast through the physics module's batched raycast;
  PerformPlaneCollisions (0xDE6090, shared with the Planes type) applies each hit: the contact fraction from the hit
  plane (none when moving away), the module's RandN draws for dampen / bounce / lifetime loss, the age (kept as percent
  of the life) advanced by lifetimeLoss x 100, a kill past 100 or outside [minKillSpeed, maxKillSpeed], the velocity
  reflected (v - 2 (v.n) n) and scaled by bounce and 1 - dampen, and for a particle alive before the hit
  RecordEmit(Collision) of every Collision sub-emitter. 43999 (22 collision modules): the Butterflies of the icosphere /
  desert / library / portal / rain scenes (World, radiusScale 0.01, lifetime loss 1, Collision -> StarCrash, Birth ->
  StarEmit), StarCrash (World, radiusScale 0.5, bounce 0, dampen 0.4; butterflies.prefab's: Planes), Rain (Planes,
  RainCrash); colliders: MeshColliders only (icosphere Structures 672 triangles, library Floor / Shelf / GlassPane,
  monitorscene's 60+ monitors and quads, desert dunes; built-in Quad / Plane where the mesh is null). A port: the
  colliders into the pack, a per-frame collision world (per-mesh BVHs in local space, the colliders' world matrices),
  the hit search in the stepped table (a step's segment against the world; a kill freezes the particle at its step's
  end, the Unity frame of the hit), collision children born at the hit (alive_sub kind 1); estimated a few ms on the
  first frame after a seek into the icosphere scene, ~0.1 ms per frame.
- **Mesh particle rotation (read)**: the geometry job's mesh vertex routine (private, 0x1342810) builds the quaternion
  from the half angles' sines / cosines with the sign table initialized at 0x3C240 ([0x1F2BD40] = (+1, +1, -1, +1),
  [0x1F2BD30] = (+1, -1, +1, +1)): x = sx cy cz + cx sy sz, y = cx sy cz - sx cy sz, z = cx cy sz - sx sy cz, w = cx cy cz
  + sx sy sz, Unity's ZXY (as ours). Before it the z angle loses a per-frame value and all three are negated when bit
  30 of the renderer data's +0x148 is set (negated angles score worse at 43a25 t45); after it the matrix's columns are
  scaled by size x a per-axis random flip (m_Flip: -1 where GenerateRandom3(randomSeed - 0x11B0D43F) < flip) and its rows
  by another argument (+0x390). Which of these makes the game's shards look less edge-on is open.

## 28. World collisions, Collision sub-emitters, the sub-emitters' emission frame; the shards' rotations (Vivify 19)

- **What the game does** (UnityPlayer.dll 1.44.1 + its PDB; listings in Vivify 18's / 19's scratch diag:
  dis-collupd / dis-worldcoll / dis-perfcoll / dis-pxintersect / dis-pxfind / dis-planecoll / dis-subemit /
  dis-recordemit): CollisionModule::Update runs after the position step. WorldCollision casts, per particle, the step's
  segment p - (velocity + animatedVelocity) x speedModifier x dt -> p with radius r = the particle's current size (its
  largest axis) x radiusScale x **0.5**, a Local-space ray's ends turned into the world, the radius not scaled.
  PhysXRaycast::ParticleIntersect sweeps a sphere of radius max(0.849 r, 1e-6) over length + 0.151 r against every
  candidate collider (bounds overlap; triggers skipped): the nearest hit's point = origin + dir x (distance - 0.151 r),
  so a particle resting on a face sits r above it. An initially overlapping sweep (PhysX's MTD, distance -depth) ends
  the search with that collider: point = origin + n_mtd x (0.151 r + depth), normal stored -n_mtd; distance exactly 0 is
  no hit. PlaneCollision (the Planes type): the first plane with p.n + d <= r and |v.n| >= 1e-4 |v|: hit = p + v t,
  t = -(p.n + d - r) / (v.n). PerformPlaneCollisions: per 4 hits three RandN draws (bounce, lifetime loss, dampen; the
  curves at time 0); age % += loss x 100; killed when that passes 100 or |v|^2 (the incoming total velocity) is outside
  [minKillSpeed^2, maxKillSpeed^2]; remaining displacement and velocity reflected (x - 2 (x.n) n), x (1 - dampen), their
  normal parts x bounce; position = hit + the displacement; stored velocity = v' / speedModifier - animatedVelocity; a
  particle alive before the hit records a Collision sub-emitter event.
- **The sub-emitters' emission frame** (ParticleSystem::Emit 0xE32010, every sub-emitter type): the child's shape is
  placed in LookRotationToMatrix(d, up), d = the parent's unit world velocity (from RecordEmit), up = Y t + Z (1 - t),
  t = |d . Z|, Y and Z the child's localToWorld columns as they are (scaled: 43999's StarCrash at scale 0.2 leans its up
  to Z), the identity for a velocity under 1e-5. Evidence: the 11 StarCrash sparkles that fell through the icosphere all
  left along +z (c15-viv-43999-butterflies, 140 s).
- **The port**: pack VERSION 14 (`Node::colliders`: MeshCollider positions / triangles per mesh, built-in meshes by
  path id, boxes, spheres, capsules; the CollisionModule tag's `planes` as node indices). bsr-particles collide.rs:
  `CollisionWorld` (the frame's colliders in world space under one BVH, rebuilt only when the set or a pose changes;
  single-sided triangles culled before the overlap test, as Unity's queries do not hit back faces), the sweep with the
  skin and the MTD, `clearance` (a lower bound of the world's distance: steps that cannot reach it skip the sweep),
  `plane_hit`, `respond`. sim.rs: a colliding system's path is stepped (the orbit / fields table, 6 floats per step, the
  noise's drift read into the segment), `collide_step` per step, kills end the table, hits recorded with the response's
  position and velocity; `alive` / `born_since` drop and shorten killed particles (born_since returns the death age:
  Birth sub-emitters stop with a killed parent), `alive_collision` emits a Collision child's bursts at each hit. scene.rs:
  `set_collision_world` (opt-in: Vivify scenes), the Planes type's planes from the plane nodes' poses, a child's frame
  at its spawn point (its states are relative to it), the Collision child's emission frame. Engine vivify.rs: the
  instances' colliders registered when a pack system collides with the world, the frame's world shared by every scene.
  Not modelled (logged): CapsuleColliders, convex MeshColliders as hulls, 2D collisions, the Medium / Low quality's
  voxel cache, a partial lifetime loss's aging, the game's own colliders (notes / sabers), collision messages / forces.
  The RandN draws are hashed per particle and hit (every surveyed module's curves are constants).
- **43999** (c15-viv-43999-butterflies): the icosphere's Structures collider (672 triangles, every face's winding agrees
  with its vertex normals). The Butterflies die on it and emit 20 StarCrash each; StarCrash rests on the top faces at
  its radius (game height / r 0.96-1.02, ours median 1.00-1.04) or falls through (resting: game 26 of 52, ours 50-60 %).
  Our butterflies' noise paths are not the game's per particle (hashed seeds), so the events' times and places differ;
  their rate is the game's order (alive at 135 s: ours 79, the game 85 of 120).
- **43a25's shards**: the renderer has m_Flip (0, 0, 0), World alignment and Unity's Quad; the mesh routine's caller
  passes a zero vector as the z angle's subtraction (0x133E670: [rbp+0x50] cleared) and the renderer's +0x120 vector as
  the row scale. The dumped rotations (x = y = z) are theta = 0.7853981 x u x age with u = GenerateRandom(randomSeed +
  0x6AED452E) of each particle's InitialModule block in the dumped system seed's stream (Top 1856776065, Bottom
  1199408895; newest particle at block 74): 30 of 32 particles per system within 1e-3 (median 6e-6). Our positions are
  the game's; our angles differ per particle (the system has autoRandomSeed: a per-run seed; Vivify systems take no
  game sequence: ParticleScene::setup_game_random skips controlled systems). So the look is the seed, not the routine.
- **Emission over distance (read, not ported)**: EmissionModule::EmitOverDistance (0xDCF320): none for a zero scalar;
  one draw of the emission state's RandN, the rate curve evaluated with it, acc += rate x |the emitter's displacement
  this frame|, n = floor(acc) particles, acc -= n. A port: births at the emitter path's cumulative distance (the node's
  world positions on a 90 Hz grid from the system's start), positions along the path.
- **The game seed for Vivify systems in comparisons (design, not done; comparison-only, the page unchanged)**:
  bsr-shot reads the freeze dump's systems under the prefab instance (`GameCore:<prefab>(Clone)/<path>` = our
  `<prefab>/<path>`) and hands each matching Vivify system its dumped randomSeed; ParticleScene gets a setter for
  controlled systems (setup_game_random skips them today) that calls Sim::set_game_random(Some((seed, offset))) with
  the offset found from the dump: the newest listed particle's InitialModule block, searched as S\scripts\rot_seed.py
  does (any per-particle draw the dump shows: the rotation module's, the size, the lifetime) and mapped to our emission
  index at that song time. 43a25's CloudsSpiral (block 74, 30 of 32 exact) and 43999's butterflies (their noise
  strengths and positions) would then compare particle by particle.

## 29. The game's random sequence in comparisons, the noise as the game steps it, the sub-emitters' prewarm; emission over distance read (Vivify 20)

- **The game seed in comparisons (bsr-shot only; the page never calls it)**: per shot, bsr-shot reads the freeze dump's
  playing systems under `<scene>:<Prefab>(Clone)/<path>` (`vivify_particle_dumps`) and hands them to
  `Vivify::anchor_particle_dumps(t, dumps)`: every drawn system of an InstantiatePrefab instance active at the shot's
  crossing frame whose path is `<Prefab>/<path>` (instances of one prefab take the dump's entries in turn) is anchored at
  its control clock at `t` (update_particles' clock: activation, simulationSpeed, an Animator-driven speed);
  `ParticleScene::anchor_dump` -> `Sim::anchor_dump(seed, tau, parts)`. Each listed particle's InitialModule block
  (lane L of the seed + 367 L streams, block b = draws b x block_len ..) is the one whose first draw is its
  Particle.randomSeed (ParticleDetail: exact), or without it the one whose draws give its start lifetime / size /
  rotation at its age (`dump_check`; the youngest searched over every block, the older ones from the younger one's
  offset on, each of the youngest's candidates chained and the longest chain kept). Its emission is the rate grid's at
  its age; game_loc's FrameTable then holds (block - emission, lane) per emission from the oldest to the youngest found,
  and the youngest's age the grid phase (`tau_shift`). Refused: rates over 30/s, bursts, gates, parents, a binding cap,
  a procedural prewarm, ages more than 2 ms off the rate grid (a random or animated rate: our births are not the
  game's), fewer than 4 found by draws alone. Earlier anchors are undone per shot. `--vivify-no-game-seeds`: hashed.
- **Results**: 43a25's CloudsSpiral (c14 t45; no ParticleDetail, by the rotation draws): 32 of 32 per system, block =
  emission (no offset), time shift 0; the 32 dumped rotations within 0.008° (age rounding), c14 14.63 -> 0.84 (shots 1 /
  2 19.58 / 37.36 -> 0.93 / 0.87). 43999's Butterflies (c15, by randomSeed): 17-32 of 17-32 per system, sizes = the
  dump's; positions see below. Refused on 512ea: BlackHole/ParticleSystemBlackhole, Scene2/Lines (1), End/Lines,
  End/Debris (random rates: ages 17-300 ms off the grid; anchoring them anyway, as a first build did, lowers 512ea's
  means further: c15 17.22, p8-mid 25.44, p10 15.99 — partial, not exact).
- **The sub-emitters' prewarm** (ParticleSystem::ComputePrewarmStartParameters 0xE34D20, CalculateSubEmitterMaximumLifeTime
  0xE38A50): with the SubModule on, the prewarm lasts the start lifetime's maximum plus the longest chain of the
  children's maximum lifetimes (recursive). 43999's Butterflies: 40 + 2 (StarCrash) = 42 s; with it the dumped blocks =
  our emission indices exactly (before: + 2). `ParticleScene::set_subemitter_prewarm` (Vivify scenes).
- **The noise as the game steps it** (`Sim::set_noise_stepped`, Vivify scenes): NoiseModule::Update (0x12A33D0) adds
  scrollSpeed x dt to the module's scroll offset in each step that updates the modules, and
  UpdateModulesPreSimulationIncremental (0xE3CB10) updates none in a step that starts without particles (`cmp rsi, rbp;
  jbe`): the scroll counts from the end of the step the first particle is emitted in (`noise_scroll_origin`; a prewarm
  steps min(duration, 1) s while > 10 s remain). The Butterflies' prewarm's first 1 s step is empty: the scroll time is
  the system time - 1 s. Evidence: the dumped particles' animated velocity at their dumped positions = the field with the
  system offset (100 x GenerateRandom(seed, 0..2)), damping 1 / frequency, the radial and the world VOL: median
  |difference| 0.37 u/s with the scroll from 0, 0.019 / 0.002 u/s (135 / 140 s) from the origin (S\scripts\
  noise_check.py). In a stepped path (orbit / fields / collisions) the field is now sampled at the step's position
  (every module's motion of the steps before included: Update1Incremental's order) and integrated with the path
  (`noise_step`) instead of its own 0.02 s table sampled on the noiseless path. The game's 135 s positions stepped that
  way at the capture's 165 Hz land on its 140 s ones within 0.025 units (median of 24; 1/90 s: 0.2; bf_hop.py).
  Census (S\diag\noise-census.txt): 43999 (Butterflies, FakeCrash, the sabers' LightningParticles), 512ea (Debris,
  Electro, Lines*), 4f82e (prewarm + sub-emitters: FlowingLines1, Lanterns, glow; noise scroll: 6 systems), 4968d (System),
  43a24 (Embers' scroll). Page-visible.
- **The comparison's step** (bsr-shot only): `bsr_particles::sim::set_path_frame` puts the stepped paths on the capture
  run's frame step (gameclock.json's median: 6.06 ms, 165 Hz in every capture so far) instead of 90 Hz;
  `--vivify-path-hz <hz>` sets one.
- **43999's butterflies particle by particle** (c15, game seed + the prewarm + the stepped noise + 165 Hz): the two
  youngest of Butterflies (4) at 1.73 / 2.73 s within 0.004 / 0.011 units of the dump; older ones diverge (median 8-13
  units: the flow is chaotic, one particle passes the radial's singular centre; the same model in Python from the dumped
  box start misses them alike). StarCrash at 140 s: the game's 3 events (40 + 20 sparkles) are ours in time (<= 6 ms) and
  place (~0.3 units), ours has one more; at 135 s the game has none, ours 3 (before: 6 / 5, none matching).
- **Emission over distance (read, not ported)**: ParticleSystem::Update1b (0xE3E0C0) computes the emitter velocity from
  the transform's position change over the frame's dt and calls EmitOverDistance ONCE per frame, before the sub-steps:
  n = floor(acc + max(curve(t / duration, u), 0) x dt x simulationSpeed x |velocity|) — one RandN draw per frame for the
  curve — sharing ONE fractional accumulator (EmissionState +4) and the spacing field (+0) with EmitOverTime (EmitCommon
  0xDCF490); StartParticles (0xE3B610) then starts those particles with that spacing before Update1Incremental. Census
  (S\diag\rod-census.txt): only 512ea sets a rate over distance (three Lines systems: Scene2/Lines (1), End/Lines,
  IntroScene/Lines), and their emitters sit at the same world position in every dump (8 freezes): no capture shows it.
  The p8-mid 185 s white arc is not it: Scene2 is inactive there in both (the game lists no Lines (1)); hiding the
  lines4 material removes the arc (BlackHole/ParticleSystemBlackhole's trails; 25 particles ours, 31 the game's).
- **43a5d's TV (data)**: at 100 s the red cloud is the Droste sphere (TTS_Scene2 Sphere, Mawntee/DrosteObject: 10 nested
  scales of `_PlayerViewTex` = OrthoCameraPlayer, a sample kept where its UV is in 0.042..0.958); our OrthoCameraPlayer
  is the red clear colour with a dark speckled disc and the notes (S\diag\rt\ocp-shot3.png). The c17 capture has no
  texel dump of it, and not because of its format.
  - Our probe (BSDlcConverter\tools\WebParityProbe) saves TexelDumps only from the materials of the renderers its
    `Materials` regexes match. Those match transform paths (StateDump.Materials -> Experiments.TextureDetails ->
    SaveTexels), not material names.
  - c17's "WaveBackground$" / "Digital Ambience$" matched no path, so nothing was dumped. c15-arealit's config matched
    a path and wrote OrthoCamera.
  - SaveTexels blits into an ARGBFloat temporary, so the R16G16B16A16_SNorm OrthoCameraPlayer (GraphicsFormat 28 in the
    game's camera dump) would come out signed.
  - It is a config change, no code: capture.py `--probe-extra` with `{"Materials": ["TTS_Scene2\\(Clone\\)/Sphere$"],
    "TextureDetails": true, "TexelDumps": ["OrthoCameraPlayer"]}`.
  - Ours draws that target as RGBA8, which loses its signed range. Rgba16Snorm needs wgpu's 16-bit-norm feature, which
    WebGPU does not have; Rgba16Float is the stand-in.

  (S = Vivify 20's scratch, vivify-agent20.)

## 30. Animated camera projections, 43a5d's TV, SNorm16 targets, point lists (Vivify 21)

- **Camera curves** (pack VERSION 15): an AnimationClip's generic binding of class 20 (Camera) whose attribute is the
  CRC-32 of "orthographic size", "field of view", "near clip plane" or "far clip plane" (`pack::CAMERA_PROPERTIES`)
  becomes `AnimTarget::Camera(name)`; the Animator pose carries them per node (`Pose::cams`; a cross-fade mixes with the
  camera's serialized value, as Write Defaults does) and the cameras render with them (`VivifyRenderer::camera_now`).
  Census of the surveyed bundles: only 43a5d (TTS_OrthoCamera on OrthoCam and OrthoCam_Pixelated, LightTest).
- **43a5d's TV**: TTS_OrthoCamera's orthographic size is 8.04 at 10 s, 5.6 at 30-40 s, 7.42 at 62 s, 11.5 from 80 s
  (serialized 10). The TV picture's cubes were 1.79x too small about the texture's centre. The same error was the TV
  case's brightness: AreaLit/Standard reads a light's texture through `_LightTexIndex`; index 2 (the screen light, the
  OrthoCamera texture) takes rgb / max(a, 0.01) (the DXBC's switch case 4 / 5: the camera texture is premultiplied by
  WaveBackground's alpha), and the too-wide view left a 6-texel alpha-0 frame (the camera's clear), 100x light where the
  case and the floor look up the screen's edges. The OrthoCamera texels now match the game's dump (mean |d| <= 0.03
  per channel; MSAA edges and the game's SNorm8 1/127 steps remain); the mips were not needed.
- **SNorm targets**: GraphicsFormat 28 (R16G16B16A16_SNorm, 43a5d's OrthoCameraPlayer) is drawn as Rgba16Float; the
  game-layer camera's copy into it clamps to [-1, 1] (`GAME_COPY_WGSL` fs_snorm, `snorm_target`; blends inside the pass
  are not clamped). The game's dump at 100 s sits on the 1/32767 grid, 0..1 (30 texels clamped at 1, none negative).
  GraphicsFormat 12 (R8G8B8A8_SNorm) stays Rgba8Unorm (renderable; the game's values are 0..1 on a 1/127 grid there).
  Rgba16Float renders, blends and filters in core WebGPU (Chrome and Firefox).
- **The 100 s red cloud** (c21-viv-43a5d-droste): TTS_ViewYoinker (spawned 84.19 s) holds ParticleSource, a mesh of one
  vertex and a 409 920-index point list (MeshTopology 5) drawn with AshleyScarlet/ParticleScreen/Visualizer, whose
  geometry program (point input, SV_PrimitiveID, at most 4 vertices) returns for primitives >= 230 400 and emits, per
  point of a 480 x 480 grid, one quad sized and offset by the OrthoCameraPlayer texel it samples (sample_l level 0),
  the audio and a noise texture. The converter keeps triangle lists only, so the draw never existed (the load log
  now says so: "renderer on "ParticleSource": mesh 12 has no submesh"). A scratch port (point lists kept for
  point-input geometry programs) draws it: 409 926 pre-pass primitives, 60.7 MB of records (37 words per point).
  Not landed: Chrome headless's GPU process peaked +69 MB; in Firefox it grows without bound at 100 s, as rebuild 21
  itself does at 40 s (a per-frame growth found here, Progress.md "Vivify 21"). Smaller records: compacting to the emitting points (the tessellation path's count / scan / emit)
  would hold 230 400 x 148 B = 34 MB; evaluating the geometry program in the draw's vertex stage needs no records at
  6 program runs per point.
- **The Droste sphere** (TTS_Scene2 Sphere, Mawntee/DrosteObject): its property block at 100 s (_Depth 7.999, _Scale 0,
  _Brightness 0.375) is our Animator's; it lerps the nested samples' rgb (the last in-range layer wins) x _Brightness,
  alpha a smoothstep of the luminance x _Glow². What it shows is the OrthoCameraPlayer content.
- **The OrthoCameraPlayer content at 100 s**: the game's is a streaked, grainy red picture (Lower Display's Digital
  Ambience raymarch, AudioLink-driven); ours with the game's own `_AudioTexture` fed in (bsr-shot, comparison-only)
  is the flat red clear with the cubes. Not resolved; the mips (9, point filter) are not drawn either.

## 31. Point lists, geometry programs in the vertex stage, Digital Ambience and FXC (Vivify 22)

- **Point lists** (pack VERSION 16): `Mesh::submeshes` holds the triangle and the point submeshes in the mesh's order
  (Unity's material i -> submesh i), `Mesh::points` flags the point lists (MeshTopology 5). A point list draws only
  through a program whose geometry stage takes points (`primitive_vertices` 1, no tessellation); its casters and
  ForwardAdd passes are skipped; a Mesh-mode particle system takes the first triangle list. Lines and quads are still
  dropped.
- **Geometry programs in the vertex stage** (`GeometryProgram::inline`, dxbc.rs `INLINE_MAX_VERTICES` = 4): for a point-input
  program of at most 4 output vertices the converter writes no pre-pass; the draw's vertex module (bindings: the frame
  block, the vertex and geometry programs' blocks, textures and samplers, the mesh's vertices / indices read-only at
  `vertex_binding` / `index_binding`, the 4-word header at `draw_binding`) runs, per output vertex (vertex index =
  primitive x 3 (n - 2) + corner), the vertex program on the point and the geometry program; `gs_emit` keeps the last
  three emitted vertices in a ring and, when the strip's triangle `local / 3` completes, the corner `local % 3` in D3D's
  strip order (an odd triangle's first two swapped), the record path's draw module's rule; a triangle the program does
  not emit is degenerate (clipped). Its cost is the program 3 (n - 2) times per primitive, so triangle input and longer
  strips keep the pre-pass (43999's 12-vertex dissolve: 30x). 43a5d's Visualizer (409 920 points, 4 vertices, 6 runs
  each): 0 px against the records path; 60.7 MB of records -> 16 B; bsr-shot frame 4.38 / 4.04 -> 4.01 / 3.75 ms (no
  cloud: 3.78 / 3.12); GPU-process memory +0 in Chrome and Firefox (records +57 / +64 MB).
- **Digital Ambience** (Mawntee/Raymarching/DigitalAmbience2D-AL, Lower Display's material slot 2 at 100 s, drawn by
  OrthoCam_Pixelated into OrthoCameraPlayer): per pixel a ray from uv x 2 - 1 (z 0.9), turned by `_TTS_HeadRotation`'s
  Euler degrees, starts at (0.25, z / 2, z) + dir / 2 with z = 0.325 x lerp(chrono(21, 28), chrono(17, 31), 0.69) +
  0.275 x fmod(_Time.y, 300) (AudioLink chronotensity texels decoded x + y << 10 + z << 20 + w << 30, / 1e5); it marches
  int(15 x band(0, 28) + 17.5) steps of dir x 0.0015 x i, each step a 10-split k-d descent of the 2-periodic cell
  (split weights w <- frac(w x 9827.57 | 15827.57) from 0.23), summing exp(-100 d_min) + (0.2 cnt (0.5 + 0.5 sin(10 z +
  1.11 cnt)))^8; the colour is the theme colour (0, 23) through HSV (value at least 0.325) x (flicker x min(2 (sum x
  0.04)^(1.6, 4.8, 16), 1))^(1 / 2.2), alpha its mean x `_Glow`. Re-done in numpy from the DXBC listing (Vivify 22's
  da_emul.py), the game's `_AudioTexture` gives the game's kind of picture (median sum 8.8, 11 % saturated).
- **FXC**: wgpu native compiles HLSL with FXC (no dxcompiler.dll on the PATH). For this program FXC removes the k-d
  loop's multiply and `frac` and sets w to 0 after the first split (`mov r5.z, l(0)`): every split counts and the sum
  saturates (bsr-shot's flat disc / flat red). naga's HLSL is correct; Chrome and Firefox draw the program right.
  Rewrites of naga's HLSL that FXC still breaks: whole-vector instead of component writes, float temporaries, no loop
  bounds, `x - floor(x)`; one that it compiles: `frac` of `asfloat(r7.w) * K` read again at the `frac` (not through the
  earlier `t27` / `r10` registers). A minimal loop of the same chain compiles right, so the trigger is not isolated.
  Consequence: bsr-shot comparisons of programs FXC miscompiles are not the page's; a native DXC (a dxcompiler.dll of
  1.8.2502+) would change every native render, so it needs its own identity round.
- **Base providers in Vivify properties**: `VivifyShow::source_at` evaluates point definitions with
  `ProviderFrame::default()`, so a SetGlobalProperty / SetMaterialProperty value from `baseHeadLocalRotation.s5`
  (43a5d's `_TTS_HeadRotation`, 0-150 s), `baseSaberAColor` / `baseSaberBColor` (`_TTS_ColorL` / `_TTS_ColorR`) is
  zero. The show parses its points into its own Heck (`Heck::begin`), whose provider keys the game never evaluates.
  Design: register the show's provider keys in the level's Heck at attach (or evaluate the show's `Providers` with the
  game's replay and inputs) and hand the frame's ProviderFrame over in `set_tracks`, which receives the TrackFrame.
- **The game-layer camera pass** draws into the main pass's 8-bit sRGB target and copies into the RenderTexture, so a
  SNorm16 / float RenderTexture of a game-layer camera (43a5d's OrthoCameraPlayer) keeps 8-bit precision.

## 32. Base providers in property events, global colours, declared properties, AudioLink's analysis (Vivify 23)

- **Base providers** (Heck BaseProviderManager: one per level; Vivify's AnimatedMaterialProperty parses its point
  definitions with Heck): `VivifyShow::set_providers` evaluates the show's own keys with the level's replay, inputs and
  player rig each frame (`set_tracks(level, tf, t)`); a running coroutine reads the frame's values, a last write its own
  frame's (a duration-0 event: its callback frame = deliveryTime; an ended coroutine: frameBefore(its end)), made once
  per event. A flat list holding a string is a one-point definition (`value is List<object>`). Users (25 surveyed):
  43a5d `_TTS_HeadRotation` (baseHeadLocalRotation.s5), `_TTS_ColorL/R` (baseSaberA/BColor); 43a1f `_EyePosition`
  (baseHeadPosition, player track); 43a24's HUD (the score family, defaulted); 4968d `_AltColor1/2` (environment
  colours, duration 0). A capture's freeze holds them (Time.timeScale 0). Not ported: Heck's Tick order (the rotation
  smoothing reads the previous frame's quaternion, ~0.3 deg on 43a5d), provider-fed SetAnimatorProperty (no user).
- **Shader.SetGlobalColor stores the colour as given** (c23's dump of `_TTS_ColorL` = the scheme's value; the
  environment port's LightmapLightWithIds colours, passed `.linear` and stored as given): Vivify global colours are no
  longer linearized. Material.SetColor
  still converts.
- **Declared properties only**: a material's saved float / colour is its value only when its shader declares the
  property (Unity's sheet is built from the shader's Properties); a leftover saved value is inert and the global / 0
  applies (43a5d's Digital Ambience: a stale `_TTS_HeadRotation` (0, 0, 0, 1), the game's dump lists `_Glow` alone).
- **AudioLink** (Aeroluna/BSAudioLink v1.1.1 = upstream llealloo/vrc-udon-audio-link 3.1.2, both MIT): the mod's
  CustomRenderTexture rt_AudioLink runs AudioLink.shader's zones per frame on GetOutputData's 4092 samples per channel
  (chronological; the window ends at the mixer block after the song time). bsr_game::audio_link ports the waveform,
  DFT (256 notes, Q 4 triangular windows, 2.5 x lut treble correction, IIR 0.45 per frame), 4-band (crossovers 0 /
  .25 / .5 / .75 of notes 29..240, log attenuation 0.68, contrast 0.63 / 0.62, thresholds .45, fade .25 / .75, the
  90 Hz history roll), VU (RMS / peak, markers, autogain 0.5 / 0.995, derate 0.1), filtered bands (0.55^(dt (x+1))),
  chronotensity (uint += float x dt x 2^20 from the init alpha's 2^30), filtered VU (0.046^dt) and the beat prototype;
  not ColorChord, the autocorrelator, the strings. Against c23's dumps: history 0.03-0.05 mean |d|, filtered
  0.01-0.04, 43a5d's chronotensity increments within 0.2-0.9 %. Per frame: the DFT, fade and autogain step per frame,
  the roll / filters / chronotensity per dt: the page steps on the replay's frames, comparisons on the run's.
- **Its cost**: the DFT's band sums (linear in the gained waveform) are computed once per frame (0.4 ms native) and
  cached; the recursion is cheap. After a seek the 8 s window first, then the prefix from the level's start in the
  background (chronotensity is exact once it arrives), then ahead.
- **The game-layer camera pass** (not ported): a Unity camera renders straight into its RenderTexture (16-bit SNorm
  for 43a5d's OrthoCameraPlayer); ours draws 8-bit and copies. Design: the pass on the RT's own format with
  environment / object pipelines keyed by it.

## 33. AudioLink in the page, its cost, the held mode (Vivify 24)

- **Why the page showed the stand-in in comparisons**: the held mode (`?t=`, `?bench`) never loads the song (main.js
  song hooks, loader `song: held === null`), so neither `_SpectrogramData` nor AudioLink ever had samples there. In normal
  play the analysis ran (rebuild 27). Proofs play from the time (`?time=`, `?gameSettings=1`) and hold by pause + seek.
- **Rebuild 27's cost**: per rendered frame up to 12 catch-up DFT frames (f64 rotation, 0.40 ms each natively), the DFT
  rows' 256 notes again and, whenever the frame advanced more than one replay frame, a 12-frame warm-up of them, and
  before the prefix arrived a replay of the recursion from the window's start: natively 7.3 ms a frame catching up,
  4.1 ms after (S of Vivify 24 oldal).
- **The port now** (bsr-game audio_link.rs): per note a precomputed window x sin / cos table (f32, 1.4 MB), dot products
  with four partial sums (wasm simd128 in the page, the same lanes natively: bit-equal); frames reading the same mixer
  block share a DFT; the background fill steps the exact recursion with a cursor (checkpoints every 64 frames); an
  evaluation continues the last one when it is near (a seek takes the nearest checkpoint); the DFT rows' IIR is exact
  over the last 16 frames' full DFTs at each frame's own gain; the samples are borrowed (`Pcm`: channel 0 is the
  spectrogram's). Natively 0.067 ms per DFT (was 0.40); in the page 0.063 (Chrome) / 0.075 ms (Firefox).
- **The budget** (bsr-web `AUDIO_LINK_BUDGET_MS` 2 ms of background DFTs a rendered frame; a window missing at most 48
  frames is completed outside it): Player.frame +1.8-2 ms while catching up, +0.3-0.4 ms (Chrome) / ~0 (Firefox, 1 ms
  timer) after; rAF 57-60 in both; a 98 s start exact after 3.3-3.6 s (Chrome) / 4.9-5.0 s (Firefox), the 8 s window
  after 0.3 / 1.0 s. The time budget scales the catch-up's duration, not the frame cost, to slower devices.
- **Channel 1**: kept only when the played difficulty requires AudioLink (`Player::audio_link_wanted`: the session's,
  else the incoming Info.dat's), handed over by song.js / main.js (26.5 MB for 150 s); maps without it allocate and
  compute nothing new.
- **Against the game**: the page's texture (read back from the GPU) equals bsr-shot's analysis within f16 for a 44.1 kHz
  song; a 48 kHz song is resampled band-limited by the browser and linearly by bsr-shot (FMOD's documented default),
  which moves the treble band up to 25 % (open). 43a5d 100 s: the Visualizer's cloud has the game's density (c23 24.60 ->
  22.09 / 17.55 -> 16.36, c21 26.94 -> 22.42 / 23.15 -> 17.85); Digital Ambience's cells sit elsewhere because its march
  position adds 0.275 x `_Time.y`, the capture run's timeSinceLevelLoad. 43999's AudioLinkScreen draws the waveform
  (rows 6-21, three offsets as R / G / B); the game's frozen capture shows a flat line (its paused source), which
  bsr-shot's freeze model reproduces.
- **Precision**: the stand-in texture is Rgba16Float (the game's R32G32B32A32_SFloat): the programs' layouts take a
  filterable texture.
- **Game-layer camera passes** (census and page prototypes, S of Vivify 24 proto): the game renders 43a5d's
  OrthoCameraPlayer (SNorm16, 256²), OrthoCamera, NoteShadows (2048²) and ThirdGimmick at 1 sample into their own
  formats; ours draws them at the main pass's 8-bit sRGB and 4 samples, then copies. Rgba16Float instead of 8-bit:
  within 3 levels at 40 s, the same distance from the game at 100 / 130 s. One sample instead of four: the TV region
  3 % closer at 40 s, the rest unchanged, and the MSAA targets saved (NoteShadows' 2048² ones are the large part).
  Porting either needs the pass keyed by (format, samples) and env / object pipeline variants for that key: Weave's
  139 draws on OrthoCameraPlayer's mask use 3 pipelines, the objects 20 kinds.

## 34. Run-to-run differences, the residual ranking, the Animator's colours on Uber (Vivify 25)

- **Two images per shot.** On 43999 c11, 43a5d c23 / p9, 43a4b c15 and 512ea p8 a render can take a second, "odd"
  image, bit-identical across runs and builds (43999 c11 shots 1-4: 33-49k px, max 34-43; 43a4b c15 shot 1: 77k px,
  max 58); the same exe gives both. `bsr-shot --vivify-digest` (vivify.rs `state_digest` / `tess_headers`,
  vivify/particles/expander.rs `digest`) hashes per shot the uniform arena, the draw order with visibility / pipelines /
  mirroring / probes, the instances' worlds, the particle records, the geometry buffers, the lights, per material the
  uniform bytes, and reads back the tessellation headers: odd and normal runs are equal in every line. The differing
  pixels are edges and thin bright features, one-sided per run. Under a parallel bsr-shot render the odd image comes
  intermittently (43999 c11 4 of 4 at one time, 0 of 5 a few minutes later); at 1 sample (`--aa 0`) the 4 interleaved
  loaded renders were one image while the 4-sample ones flipped 3 of 4 times. Not found in our code (no atomics, single
  queue, waited readbacks, no time-based decisions, a deterministic converter); likely the driver's MSAA path for blended
  fragments (Progress.md "Repeat 1"); the page shares the driver.
- **The residual ranking** (Progress.md "Vivify 25" item 2, area with |d| > 24 x its |d|): 43a4a p7 not comparable
  natively (the harness camera's pose, the video's stand-in texture); 43999's 135 / 140 s feedback mosaic (section 25);
  512ea's random rates (section 29); 43a5d's Scene 1 sky (below); 43999's 154 s podium (the feedback frames drawn first
  cover the view: `--vivify-no-history` 43.07 -> 37.18, not traced further); 43a4b's warp streaks (hashed draws);
  43a5d's 100 s Digital Ambience (page 15-22: the capture's `_Time.y`).
- **43a5d's sky sphere** (TTS_Scene1 "Sphere", SkyCubeCol, BeatSaber/Uber: saturate(PBR) with alpha 0): its colours come
  from Animator curves — `_Color` [HDR], `_AlbedoColor` / `_LightColor` / `_AmbientLight` plain Colors. Converting
  every animated colour gamma -> linear (Vivify 15's rule, from the AreaLit LightMesh's [HDR] `_LightColor` at 40 s)
  gives 0.63 linear where the game shows 0.99 at 10 / 68 s. `bsr-shot --vivify-anim-colors raw|hdr|nonhdr` (diagnostic:
  none / only [HDR] / only plain converted): [HDR]-only brings c13's four shots from 15-44 to 0.9-1.9 and c15's 10 s from
  22.7 / 15.3 to 1.9 / 1.4, but lightens the 40 s sky the game shows black (c15 shots 3-4: 2.00 / 2.33 -> 2.75 / 4.32),
  where the raw curves hold `_AmbientLight` -0.48. No single flag-based rule fits both times: the game's own values (a
  probe dump of the sphere's property block at 10 / 40 / 68 s) or a numeric run of the Uber fragment decide the rule.

## 35. Animated colours as the game stores them, [Gamma] material floats (Vivify 26)

- **The Animator's colours** (capture c26-viv-43a5d-sky, WebParityProbe `Materials` + `Matrices` / `BlockProps` dumps of
  the renderers 43a5d's Scene 1 Animators colour, at 10 / 40 / 68 s): a renderer's MaterialPropertyBlock (read with
  GetVector: the stored value the shader sees) holds every animated colour converted gamma -> linear, [HDR] or not, on
  every material of the renderer (the Sphere's SkyLight [HDR] `_LightColor` and SkyCubeCol's plain one share the block);
  a negative curve value converts linearly (`_AmbientLight` -0.481 -> -0.0372 = x / 12.92); above 1 by x^2.2
  (CamColour 3.57 -> 16.44). GetColor returns the gamma value back. This is Vivify 15's rule; the A/B of section 34
  matched 10 / 68 s by coincidence.
- **[Gamma] floats / vectors** (SerializedPropertyFlags 32; Unity's Standard family declares `[Gamma] _Metallic`): in
  linear colour space Unity's material sheet holds them converted gamma -> linear (a float its value, a vector x y z), so
  a saved `_Metallic` 0.5 reaches the program as 0.214. 43a5d's BeatSaber/Uber sky with equal colours was 0.636 x the
  game's on every unsaturated pixel = the diffuse factor (1 - 0.96 x 0.5) / (1 - 0.96 x 0.214). vivify.rs
  `material_slot` / `sheet_value`: saved values, the shader's defaults and SetMaterialProperty events (Material.SetFloat
  goes through the same sheet: no map does it, by Unity's documented rule) are converted; Animator / MPB writes of such a
  property stay raw (MaterialPropertyBlock has no shader flags; no surveyed map animates one). The load logs each
  material's [Gamma] values. Census (28-pair set): 43a5d (Uber 0.5, AreaLit/Standard TVMat 0.35, LightMesh 0.438), 43a4b
  (17 UberFogNT / Uber / UberFog materials 0.129-0.721: the 250 s hills), 43a25 (Silent/Clear Water `_FoamDistortion`
  0.516, not in its shots), the rest 0 / 1 / unset.
- Not the sky: Scene 1's Smonk (Mochie/Particles, additive, `_DistortionBlend` 0.621 of the GrabPass) adds 2 % there.
- **A Blit that draws nothing** (vivify.rs `run_steps` / `blit_into`): when none of a step's passes has a pipeline (a
  program the device refused: natively FXC's X3511 on 43999's PostProcessing/VolumetricFog, "unable to unroll loop"),
  the image or the screen texture stays as it was (and its content time); before, the chain swapped to its other
  texture and showed an older frame (43999 at 154 s: the 55.46 s tile.mat frame, or a noise field after the feedback
  history). A material's first drawn pass clears a chain texture.
- **Unity 2021 RenderTextures' depth** (bsr-vivify scene.rs `render_texture`): 2021.2+ serializes `m_DepthStencilFormat`
  (a GraphicsFormat: 90 D16_UNorm, 91 D24_UNorm, 92 D24_UNorm_S8_UInt, 93 D32_SFloat, 94 D32_SFloat_S8_UInt) instead of
  `m_DepthFormat`; read as 16 / 24 / 32 depth bits. 43999's ShadowTexture (`m_ColorFormat` 0, D16) is a depth-only
  texture again (it was a black colour target), which its VolumetricFog Blit samples as the light's depth.
- **43999's VolumetricFog** (open): a march along the view ray to the scene depth, `_Quality` steps, each lit (+) or
  shadowed (-) by `z / w (_Matrix0-3) - 0.001 >= 1 - _ShadowTex.r`, times `_Attenuation` x exp2(-0.144 d); the page draws
  the frame near black where the game shows grey fog (page 45.7 / 38.4 at 154 s): as if nearly every step were
  shadowed. Next: the game's fog inputs at 154 s from a probe capture. (Solved by Vivify 27, section 36.)

## 36. The camera's own matrices in Blits, depth-only cameras' readers, the harness's play window (Vivify 27)

- **The camera's own matrices** (vivify.rs `FrameValues::with_camera`, `blit_into`): Unity keeps per camera
  `unity_CameraProjection` / `unity_CameraInvProjection` / `unity_WorldToCamera` / `unity_CameraToWorld`
  (UnityPerCameraRare); Graphics.Blit's GL.LoadOrtho replaces the view and the projection, not these. Image effects
  rebuild their view rays from them: 43999's PostProcessing/VolumetricFog takes `unity_CameraInvProjection` x (uv x 2 - 1,
  0, 1), negates z and turns it by `unity_CameraToWorld`. Our Blits had inverse(LoadOrtho), a singular matrix: NaN rays,
  the frame black. `unity_WorldToCamera` / `unity_CameraToWorld` are Unity's camera space (+z forward, the transform's
  rotation and position: the view matrix with z negated; `Src::CamView` / `CamViewInv`), not the view's -z
  (`unity_MatrixV` / `unity_MatrixInvV`). Readers in the 27 surveyed bundles: 43999's fog (a Blit) and 4d66f's
  Unlit/BlackHole (renderers; the same idiom, no capture); 512ea's Poiyomi programs read `unity_CameraProjection` only.
  Not changed: the shadow cascades' and probe faces' fills give casters / probe draws their own camera's values (no
  surveyed caster reads them).
- **Depth-only cameras' readers** (vivify.rs `render_camera`, `extra_key_draws`): a prefab camera leaves out the draws
  sampling its texture, except for a depth-only RenderTexture, whose pass writes the depth buffer while those draws read
  its colour copy (R16Float, the frame before). The game draws them: the c27 dump of 43999's ShadowTexture (podium
  ShadowCamera at (2, 10, 8), fov 90, 0.3-15, D16, reversed Z) holds the floor and the podium in every texel (r
  0.0044-0.0322, mean 0.009944); ours now 0.009943, |d| 8e-6. Only 43999 has depth-only cameras (its podium and desert
  ShadowCameras).
- **The fog then**: the materials' `_Matrix0-3` are the ShadowCamera's 0..1 projection (z / w = 1.0204 - 0.306 / d);
  the test `z / w - 0.001 >= 1 - _ShadowTex.r` subtracts in the podium's shadow and adds elsewhere in the 45-degree cone,
  x `_Attenuation` 0.4 (the Blit's property) x exp(-0.1 d) / `_Quality`, times `_Color` 0.199 ([HDR], as given), on the
  scene. The game's MainEffect source (`@MainEffectSource`) vs ours (bsr-shot `--vivify-dump-before`): mean |d| 0.0013
  linear.
- **bsr-shot on Vulkan** (`--vulkan`, diagnostics): wgpu's Vulkan backend compiles through naga's SPIR-V, so programs
  D3D12's FXC refuses (X3511: VolumetricFog's derivative sample in a loop of varying count) draw natively; the page's
  D3D12 path is Dawn's (DXC). Not the comparisons' default (FXC miscompiles other programs differently: section 31).
- **The pcref harness's play window**: BSQBenchmark renders the frames between its freezes into the game's desktop
  window (the ReplayerViewCamera with no target texture, fov 90) and only the frozen frames into its 1920 x 1080
  capture texture at the capture fov. Vivify creates a declared (CreateScreenTexture) texture once, from the camera's
  first OnRenderImage source, and never resizes it (PostProcessingController.CreateDeclaredTextures): in the captures
  `_ScreenTex` is 320 x 180 (c27's GlobalTextures dump, ARGB32), and so are the bases of every other declared texture
  (43999's bloom chain `_Half` .. `_Sixteenth` at 154 s). 43999's icosphere feedback (TrippySkybox samples `_ScreenTex`)
  is therefore built from 320 x 180 frames and shown magnified: the game's blocks and grain. In real play the texture
  has the eye's size, as the page's canvas size. bsr-shot `--vivify-harness-play 320x180:90` (comparisons only): the
  declared textures at that base size (`VivifyRenderer::screen_base`), the history frames at that size and fov, then
  60 settle frames at the shot's camera with the time stopped (BSQBenchmark captureSettle). c27 132.3-135 s 40.11 /
  34.58 / 52.11 / 44.92 / 49.28 -> 31.36 / 26.96 / 42.17 / 33.35 / 49.27; c15 135 / 140 s 57.50 / 39.29 / 50.09 / 38.09 ->
  50.14 / 37.87 / 46.80 / 36.52. Left: the play camera's poses (the replay's head, not the shot's pose), the page's own
  in-world HUD burned into a held feedback.
- **A stopped clock** (vivify.rs `prepare_samples`' dt): Unity's `unity_DeltaTime` at timeScale 0 is (0.0001, 10000, 0.005,
  200) (c27's dump during the freezes); a frame whose song time does not advance (the page paused or held, a capture's
  freeze) now gives 0.0001 (was 1/60), a seek (back, or on by 0.5 s or more) still a frame's step. Only 43999's
  TrippySkybox reads `unity_DeltaTime` (census): its warp, hue shift and saturation push stand still while paused, as in
  the game's pause; the page's held shots then keep whatever the feedback held (its own HUD included).
- **Comparison notes**: held page shots near a song's end need a start before the hold (`proof_shots.py --lead`), or the
  end state's RESTART SONG button is in the shot.

## 37. Compressed meshes, Texture2DArrays, MaterialOverride video, bfi (Vivify 28)

The user's reports on playlist 106443 (every top replay 1.40.8): Light 5129a (the playlist's version efd6e730) black
after a few seconds, Fall Away 51304 white text squares, Heartbeat 512a6 white floating screens, One of These Mornings
512a9 black for 1:19, RSIH 512c7 a white TV. Three causes, all ours; the page's console showed the first.

- **Mesh Compression** (assets.rs `load_compressed`): a mesh imported with Mesh Compression (m_MeshCompression 1-3)
  keeps an empty m_VertexData and m_IndexBuffer; its data are PackedBitVectors in m_CompressedMesh: `m_NumItems` values
  of `m_BitSize` bits, low bit first across `m_Data`'s bytes; floats map 0 .. 2^bits - 1 onto m_Start .. m_Start +
  m_Range. Positions 3 a vertex; the UV channels m_UVInfo lists (4 bits a channel: bit 2 present, bits 0-1 dimension -
  1, the channels one after another; 0: uv0 / uv1 two-dimensional by the count); normals and tangents as x / y, z from
  the unit length with its sign in m_NormalSigns / m_TangentSigns (tangents two bits a vertex: z, then w); m_FloatColors 4
  a vertex; m_Triangles the indices. Not decoded: a compressed skin (m_Weights / m_BoneIndices; logged, drawn
  unskinned). Checked against the meshes' own data (Light's 33 compressed meshes, Mornings' "ant01.001": 67 080
  vertices, 394 752 indices): every index below the vertex count; every position inside m_LocalAABB except three flat
  meshes' vertices by 1.4-3.3 mm (their quantization step); the vertex normals agree with the triangles' winding
  (Unity's clockwise fronts, face normal cross(b - a, c - a)) on 99.93 % of the triangles (uncompressed meshes 100 %;
  the other z-sign reading 0.1-98 %). The earlier rounds' maps (43a5d, 43999, 512ea, 43a1f, 4d482) have none.
- **Index ranges** (vivify.rs, a renderer's draws; `GpuMesh::index_count`): a submesh reading past its mesh's indices
  is not drawn (one log line per mesh). Before, the converter's empty mesh got a 12-byte placeholder index buffer and its
  caster draws asked for 579 / 393 216 indices: Dawn's "Index range ... does not fit in index buffer size (12)" in the
  "vivify shadow map" and "soft depth" passes made the frame's command buffer invalid, so nothing was presented (Light
  from its first caster's frame, Mornings while "intro 1" lives, 0-79.05 s); natively wgpu panicked ("Index 579
  extends beyond limit 3"). Light's first ~27 s stay dark by design: its intro Animator turns the Spot Light on between
  26 and 28 s.
- **Texture2DArray** (class 187; assets.rs `array_format`, scene.rs `texture_levels`, vivify.rs `upload_texture`):
  m_Format is a GraphicsFormat (3 / 7 R8G8B8 sRGB / UNorm; 4 / 8 R8G8B8A8; 96 / 97 DXT1; 100 / 101 DXT5; 108 / 109 BC7;
  others refused with a log line), m_Depth slices, each slice with its mip chain (slice-major, as a cubemap's faces:
  checked on RSIH's BC1 / BC7 arrays, slice 0's next level is its own mip 1, mean |d| 1.4-2.9 to the downsample vs 12-29
  read mip-major). Uploaded as a 2D array texture (pack `Texture::layers`, VERSION 17), bound to `texture_2d_array`
  slots. Past the device's maxTextureArrayLayers (256 at WebGPU's default limits) the default array stands in (logged).
  Fall Away's text is MSDFShaderUn/TextPrint (an MSDF "shader printf": each glyph quad picks a slice of the 32 x 64 x 256
  RGB24 atlas "balls"), not TextMeshPro: the game draws it for every version; on our 1x1 white default array every glyph
  was a white quad. The atlas has exactly 256 slices: it fits the default limits.
- **VideoPlayer MaterialOverride** (render mode 3; scene.rs, vivify_video.rs): Unity draws the clip "into a
  user-specified property of the current GameObject's material": m_TargetMaterialProperty ("_MainTex" when empty) of
  m_TargetMaterialRenderer, or with none "the first Renderer of the current GameObject" (the VideoRenderMode /
  targetMaterialRenderer docs). The converter gives the player a texture of the clip's size (a pack RenderTexture with
  the clip, as the RenderTexture mode's target) and the renderer copies of its materials with that property set (only
  that renderer shows the video); the engine's video frames take mode 3 like mode 2. Events setting a copied material's
  asset don't reach the copy (logged; no surveyed map does it). Natively bsr-shot has no decoder (the material's default
  stands in, as for RenderTexture mode); the app lists these players in `vivify_video_frames` like the RenderTexture
  ones, its decoders as they are (Media Foundation; WebM where Windows has VP8 / VP9; macOS VideoToolbox's VP9).
- **CustomRenderTexture** (class 86): one without an update material (m_Material none) is a RenderTexture (Fall Away's
  living-room TV: its VideoPlayer plays "zedres1" into the CustomRenderTexture "Balls"); one its own shader updates is
  not drawn yet.
- **bfi** (dxbc.rs, opcode 140; from Microsoft's "bfi (sm5 - asm)" reference): width / offset = src0 / src1 & 31,
  bitmask = (((1 << width) - 1) << offset) & 0xffffffff, dest = ((src2 << offset) & bitmask) | (src3 & ~bitmask). Fall
  Away's 47 Poiyomi Toon programs failed on it: the page drew them from the Android bundle's GLSL, natively the whole
  living room was missing. The page now draws the Windows programs (with their VERTEXLIGHT_ON / SHADOWS_SCREEN
  variants: 120 -> 264 programs, 2515 -> 5854 draws) and no longer fetches the Android bundle (10.2 MB); the living room
  is lit as the D3D programs light it (the lamp's glow on the ceiling: Progress.md "Vivify 28"). Its cost: Chrome bench
  5-35 s p50 3.1-3.5 -> 4.8-4.9 ms, p95 6.1-7.9 -> 13.9-15.5 ms; Vivify's load 4.8-5.0 -> 9.8-12.2 s (Chrome) and 17.6
  -> 39.5-40.6 s cold (Firefox: the translation 4.7-5.0 -> 11.6-12.4 s, the serial pipeline compiles 8.7-9.1 -> 23.6-24.3
  s, 10 -> 232 variant pipelines); measured with the box's GPU streamer at 37-87 %.
- **Not drawn, noted**: RSIH's Mochie/Water (pass 1 needs 19 textures, over the 16-texture limit; its other variant a
  vertex output past location 15; its GLSL fails validation too); its three Texture2DArrays now convert but nothing
  draws them.

## 38. MaterialSlot swaps on particle renderers, animated Renderer.enabled, shared video clips (Vivify 29)

The user's reports of 11-30 after rebuild 50: Fall Away 51304's hyperdrive (1:16-2:09) "suspiciously empty" and 2:26-3:06
"too bright" (settled against two game captures of replay 31979883, 1.44.1 harness), Heartbeat 512a6's right Winamp
screen missing (page JS), and The 15 Sublimit's first-person camera (not Vivify: bsr-player, Progress.md "Vivify 29").

- **Stencil portals (Fall Away's design, from its data).** Each scene's materials test stencil Equal <the ref the
  previous scene's door writes> (Unlit/StencilMaskUnlit cubes, Always / Replace: 136, 200, 250, 5, 99): the next scene
  shows through the door only. At the switch the scene's clips swap its materials (MaterialSlot PPtr curves) to copies
  testing NotEqual <the next door's ref>, and the previous scene is destroyed with its door. The engine's stencil state
  was right; what was missing were the swaps and one more curve kind.
- **MaterialSlot curves on ParticleSystemRenderers** (vivify.rs `build_particles`, `slot_options`,
  `particle_slot_shows`): slot 0 is the particles' material, slot 1 the TrailModule's; a particle renderer gets a draw
  per material its slots can show (its own, then the ones its instance's clips swap in), each drawn while its slot
  shows it, as MeshRenderers have done since Vivify 5. Fall Away: HyperDrive01 / Hyperdrive02 swap their stars,
  thingies and the streaks' trails at 76.95 s / ~190 s from Equal 136 / 250 materials to NotEqual 200 / 5 copies (the
  game's renderer dump at 80 / 128 s lists exactly those, 99 / 526 particles alive); before, the hyperdrives drew
  nothing at all. Catalog: 512ea's end.prefab (Debris / Lines at clip time 231 s) and tvgimmick.prefab (its trails and
  Debris at 81.5-115 s) use them too.
- **Renderer.enabled curves** (pack VERSION 18, `AnimTarget::RendererEnabled`; anim.rs: the binding on MeshRenderer 23 /
  SkinnedMeshRenderer 137 / ParticleSystemRenderer 199 with attribute CRC-32("m_Enabled") = 3305885265, not PPtr;
  vivify/anim/pose.rs: the pose's per-node flag, value > 0.5, cross-fades by weighted share with the renderer's own flag
  standing in; `draw_live`): the renderer's draws hide while it is off (a particle system keeps simulating, as in Unity),
  and a prefab-disabled renderer a clip can switch on now gets draws. Fall Away's Spacescene02Fullmove turns its eight
  FakeWorld "explosion" cubes (emission 20, scale to 1300) off at 146.27 s; the game's dump at 150-170 s: enabled false.
  Before, the converter dropped the binding silently and the cubes covered the view (the user's "too bright" from
  2:26 = 146 s). Catalog: Light 5129a's intro Sphere (off at clip time 26.63 s) uses it too.
- **One video element per (clip, clip time)** (site\src\app\vivify.js `playVideos`): players of one clip at one time share an
  element, synced once per frame and copied into each texture. Heartbeat's three MaterialOverride players of "Heartbeat
  Winamp": the shared element, synced once per player, was paused and sent back every frame, and the later players got
  no frame in Chrome while playing.
- **Catalog, before / after** (bsr-shot `--vivify-frame` at the curve times; the other scanned maps, 43a5d, 43999, 43a1f,
  4d482, Mornings, Heartbeat, RSIH, carry neither curve kind and render byte-identical): 512ea at 110 / 115 s:
  tvgimmick's Debris / Debris (1) draw "TunnelNotes 1" (stencil NotEqual 6, the clip's key from 106.35 s) instead of the
  prefab's "TunnelNotes" (Equal 4): debris shards across the view; at 100 s the Particle System's trail (slot 1, key from
  94.85 s) shows its pink swirl; at 233 s End's Debris / Lines switch to "CubeStencil2" / "linesStencil2" (Equal 45, the
  CRT's StencilEnd mask) at clip time 231 s, the same key as the End scene's MeshRenderer swaps that were already
  drawn. Light at 40.1 s: the intro instance draws 84 -> 83 (the Sphere renderer off since clip time 26.63 s), 755 px
  max 6. No game capture covers these times; the change follows the clips' data.
