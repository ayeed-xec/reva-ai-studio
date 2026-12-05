import { useState } from 'react';
import { Button, ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { Tabs } from '../../ui/Tabs';
import { HistoryTab } from './HistoryTab';
import { PeopleTab } from './PeopleTab';
import { RolesTab } from './RolesTab';

export default function AccessPage() {
  const [editable, setEditable] = useState(false);
  return (
    <>
      <PageHead
        title="Roles and permissions"
        subtitle="Advanced. What each role may do in the studio. To give someone a role, use People. Every change is written in History."
        actions={
          editable ? null : (
            <div className="flex gap-2">
              <ButtonLink to="/admin/users">Open People</ButtonLink>
              <Button
                onClick={() => {
                  setEditable(true);
                }}
              >
                Allow changes
              </Button>
            </div>
          )
        }
      />
      <Tabs
        label="Role permissions"
        tabs={[
          { id: 'roles', label: 'Roles', panel: <RolesTab editable={editable} /> },
          { id: 'people', label: 'People', panel: <PeopleTab editable={editable} /> },
          { id: 'history', label: 'History', panel: <HistoryTab /> },
        ]}
      />
    </>
  );
}
