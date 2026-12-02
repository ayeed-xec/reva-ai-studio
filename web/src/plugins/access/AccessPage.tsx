import { PageHead } from '../../ui/PageHead';
import { Tabs } from '../../ui/Tabs';
import { HistoryTab } from './HistoryTab';
import { PeopleTab } from './PeopleTab';
import { RolesTab } from './RolesTab';

export default function AccessPage() {
  return (
    <>
      <PageHead
        title="Roles and access"
        subtitle="Decide who can do what in the studio. Every change is written in History."
      />
      <Tabs
        label="Roles and access"
        tabs={[
          { id: 'roles', label: 'Roles', panel: <RolesTab /> },
          { id: 'people', label: 'People', panel: <PeopleTab /> },
          { id: 'history', label: 'History', panel: <HistoryTab /> },
        ]}
      />
    </>
  );
}
