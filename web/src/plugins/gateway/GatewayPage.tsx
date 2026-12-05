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
        subtitle="How many requests reach the class model at once, which classes go first, and how long each answer may be."
      />
      <div className="flex flex-col gap-4">
        <QueuePanel />
        <UsagePanel />
        <ModelsPanel />
        <SettingsPanel />
        <LabCapsPanel />
        <PersonalCapsPanel />
      </div>
    </>
  );
}
