import { PageHead } from '../../ui/PageHead';
import { LabCapsPanel, PersonalCapsPanel } from './CapsPanels';
import { QueuePanel, UsagePanel } from './LoadPanels';
import { ModelsPanel } from './ModelsPanel';
import { SettingsPanel } from './SettingsPanel';

export default function GatewayPage() {
  return (
    <>
      <PageHead
        title="Class model limits"
        subtitle="How many requests the class model takes at once, which work goes first, and how long answers may be."
      />
      <QueuePanel />
      <SettingsPanel />
      <LabCapsPanel />
      <PersonalCapsPanel />
      <UsagePanel />
      <ModelsPanel />
    </>
  );
}
