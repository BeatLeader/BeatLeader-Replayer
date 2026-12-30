<script lang="ts">
  import { unknownItem, type Special } from "../panel.ts";
  import AnalyzeSong from "../specials/AnalyzeSong.svelte";
  import AudioVolume from "../specials/AudioVolume.svelte";
  import AutoplayWarning from "../specials/AutoplayWarning.svelte";
  import CameraButtons from "../specials/CameraButtons.svelte";
  import CameraModes from "../specials/CameraModes.svelte";
  import CinemaOffset from "../specials/CinemaOffset.svelte";
  import CustomHitSound from "../specials/CustomHitSound.svelte";
  import CustomLevelsFolder from "../specials/CustomLevelsFolder.svelte";
  import CustomModel from "../specials/CustomModel.svelte";
  import EnvironmentParts from "../specials/EnvironmentParts.svelte";
  import FreeCameraPose from "../specials/FreeCameraPose.svelte";
  import HsvConfigs from "../specials/HsvConfigs.svelte";
  import JumpDistance from "../specials/JumpDistance.svelte";
  import MapViewFolder from "../specials/MapViewFolder.svelte";
  import MapViewNotes from "../specials/MapViewNotes.svelte";
  import OpenInApp from "../specials/OpenInApp.svelte";
  import OpenPlaylist from "../specials/OpenPlaylist.svelte";
  import OpenReplayFiles from "../specials/OpenReplayFiles.svelte";
  import PhoneSpeed from "../specials/PhoneSpeed.svelte";
  import ProfileColors from "../specials/ProfileColors.svelte";
  import RenderQueue from "../specials/RenderQueue.svelte";
  import ResetColors from "../specials/ResetColors.svelte";
  import SchemeColors from "../specials/SchemeColors.svelte";
  import SettingsFile from "../specials/SettingsFile.svelte";
  import SubTabs from "../specials/SubTabs.svelte";
  import { usePanel } from "../context.ts";

  interface Props {
    item: Special;
    tab: string;
  }

  // `tab`: the pane's
  let { item, tab }: Props = $props();

  const panel = usePanel();
</script>

<div class="searchItem" hidden={panel.searchHides(item)}>
  {#if item.special === "mapViewNotes"}
    <MapViewNotes />
  {:else if item.special === "mapViewFolder"}
    <MapViewFolder />
  {:else if item.special === "jumpDistance"}
    <JumpDistance {item} />
  {:else if item.special === "subTabs"}
    <SubTabs {item} {tab} />
  {:else if item.special === "customModel"}
    <CustomModel {item} />
  {:else if item.special === "environmentParts"}
    <EnvironmentParts {item} />
  {:else if item.special === "cinemaOffset"}
    <CinemaOffset />
  {:else if item.special === "schemeColors"}
    <SchemeColors {item} />
  {:else if item.special === "profileColors"}
    <ProfileColors {item} />
  {:else if item.special === "resetColors"}
    <ResetColors />
  {:else if item.special === "hsvConfigs"}
    <HsvConfigs />
  {:else if item.special === "cameraModes"}
    <CameraModes />
  {:else if item.special === "cameraButtons"}
    <CameraButtons />
  {:else if item.special === "freeCameraPose"}
    <FreeCameraPose />
  {:else if item.special === "audioVolume"}
    <AudioVolume />
  {:else if item.special === "customHitSound"}
    <CustomHitSound />
  {:else if item.special === "analyzeSong"}
    <AnalyzeSong />
  {:else if item.special === "phoneSpeed"}
    <PhoneSpeed />
  {:else if item.special === "autoplayWarning"}
    <AutoplayWarning />
  {:else if item.special === "openReplayFiles"}
    <OpenReplayFiles />
  {:else if item.special === "openInApp"}
    <OpenInApp />
  {:else if item.special === "customLevelsFolder"}
    <CustomLevelsFolder />
  {:else if item.special === "openPlaylist"}
    <OpenPlaylist />
  {:else if item.special === "settingsFile"}
    <SettingsFile />
  {:else if item.special === "renderQueue"}
    <RenderQueue />
  {:else}
    {unknownItem(item)}
  {/if}
</div>
