import { useState } from 'react';
import { Button, ButtonLink } from '../../ui/Button';
import { ConfirmDialog } from '../../ui/Dialog';
import { PageHead } from '../../ui/PageHead';
import { Tabs } from '../../ui/Tabs';
import { HistoryTab } from './HistoryTab';
import { PeopleTab } from './PeopleTab';
import { RolesTab, type RoleEditor } from './RolesTab';
import { useUnsaved } from '../../shell/unsaved';

const closed: RoleEditor = { kind: 'closed' };

export default function AccessPage() {
  const [editable, setEditable] = useState(false);
  const [tab, setTab] = useState('roles');
  const [editor, setEditor] = useState<RoleEditor>(closed);
  const [touched, setTouched] = useState(false);
  useUnsaved(touched);
  const [leavingTo, setLeavingTo] = useState<string | null>(null);

  function openEditor(next: RoleEditor) {
    setTouched(false);
    setEditor(next);
  }

  function openTab(next: string) {
    setLeavingTo(null);
    setTab(next);
    openEditor(closed);
  }

  return (
    <>
      <PageHead
        title="Role permissions"
        subtitle="What each role may do. To give someone a role, use People."
        actions={
          <>
            <ButtonLink to="/admin/users">Open People</ButtonLink>
            {!editable ? (
              <Button
                onClick={() => {
                  setEditable(true);
                }}
              >
                Allow changes
              </Button>
            ) : tab === 'roles' && editor.kind === 'closed' ? (
              <Button
                variant="primary"
                onClick={() => {
                  openEditor({ kind: 'new' });
                }}
              >
                New role
              </Button>
            ) : null}
          </>
        }
      />
      <Tabs
        label="Role permissions"
        selected={tab}
        onSelect={(next) => {
          if (touched && editor.kind !== 'closed') {
            setLeavingTo(next);
          } else {
            openTab(next);
          }
        }}
        tabs={[
          {
            id: 'roles',
            label: 'Roles',
            panel: (
              <RolesTab
                editable={editable}
                editor={editor}
                onEditor={openEditor}
                onTouched={() => {
                  setTouched(true);
                }}
              />
            ),
          },
          { id: 'people', label: 'People', panel: <PeopleTab editable={editable} /> },
          { id: 'history', label: 'History', panel: <HistoryTab /> },
        ]}
      />
      {leavingTo === null ? null : (
        <ConfirmDialog
          title="Leave without saving?"
          detail="What you changed in this role is not saved and will be lost."
          confirm="Leave without saving"
          dismiss="Keep editing"
          danger
          onConfirm={() => {
            openTab(leavingTo);
          }}
          onClose={() => {
            setLeavingTo(null);
          }}
        />
      )}
    </>
  );
}
