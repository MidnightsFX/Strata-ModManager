import { useShell } from "../shell/store";
import { gameUi } from "../games/registry";
import { ImportDialog } from "./ImportDialog";
import { ShareDialog } from "./ShareDialog";
import { useSharing } from "./store";

export function SharingHost() {
  const { sharing, importing } = useSharing();
  const { profiles } = gameUi(useShell((s) => s.game)).profiles.useProfiles();
  const profile = profiles.find((p) => p.id === sharing);
  return (
    <>
      {profile && <ShareDialog profile={profile} onClose={() => useSharing.setState({ sharing: null })} />}
      {importing && <ImportDialog from={importing} />}
    </>
  );
}
