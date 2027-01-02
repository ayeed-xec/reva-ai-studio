import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useRef, useState } from 'react';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button } from '../../ui/Button';
import { ConfirmDialog } from '../../ui/Dialog';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { EmptyState } from '../../ui/states';
import { useToasts } from '../../ui/toasts';
import { saveTemplate, templatesQuery, type NotificationTemplate } from './api';
import { TemplateEditor } from './TemplateEditor';
import { TopicName, topicName } from './topics';
import { formatDate } from '../../ui/formatDate';
import { useUnsaved } from '../../shell/unsaved';

export default function TemplatesPage() {
  const templates = useQuery(templatesQuery);
  const queryClient = useQueryClient();
  const showToast = useToasts((state) => state.show);
  const [editing, setEditing] = useState<NotificationTemplate | null>(null);
  const [edited, setEdited] = useState(false);
  useUnsaved(edited);
  const [leavingFor, setLeavingFor] = useState<{ template: NotificationTemplate | null } | null>(null);
  const [round, setRound] = useState(0);
  const editor = useRef<HTMLDivElement>(null);
  const save = useMutation({
    mutationFn: saveTemplate,
    onSuccess: async (saved) => {
      open(null);
      showToast(`Saved the message for ${topicName(saved.topic)}.`, 'ok');
      await queryClient.invalidateQueries({ queryKey: templatesQuery.queryKey });
    },
  });

  function open(template: NotificationTemplate | null) {
    save.reset();
    setLeavingFor(null);
    setEdited(false);
    setRound((now) => now + 1);
    setEditing(template);
    editor.current?.focus();
  }

  function ask(template: NotificationTemplate | null) {
    if (edited) {
      setLeavingFor({ template });
    } else {
      open(template);
    }
  }

  return (
    <>
      <PageHead
        title="Notification messages"
        subtitle="The text people receive for each event. An event with no template is retried until you write one."
      />
      <QueryStatus query={templates} loading="Loading the templates" failure="The templates could not be loaded">
        {(list) => (
          <div className="grid items-start gap-8 xl:grid-cols-[minmax(0,1fr)_24rem]">
            <div className="min-w-0">
              {list.length === 0 ? (
                <EmptyState
                  title="No templates yet"
                  detail="Write the first one here. Notifications for a topic wait until its template exists."
                />
              ) : (
                <ul
                  aria-label="Notification messages"
                  className="divide-y divide-line/70 overflow-hidden rounded-lg bg-bg shadow-cell"
                >
                  {list.map((template) => (
                    <li
                      key={template.topic}
                      className="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-x-6 gap-y-2 px-6 py-3.5 text-sm hover:bg-side md:grid-cols-[minmax(0,1fr)_minmax(0,1fr)_auto]"
                    >
                      <div className="min-w-0 wrap-anywhere">
                        <TopicName topic={template.topic} />
                      </div>
                      <div className="flex min-w-0 flex-col gap-0.5 max-md:col-start-1">
                        <span className="wrap-anywhere">{template.subject}</span>
                        <span className="text-muted">Changed {formatDate(template.updated_at)}</span>
                      </div>
                      <div className="max-md:col-start-2 max-md:row-span-2 max-md:row-start-1">
                        <Button
                          aria-label={`Edit ${topicName(template.topic)}`}
                          onClick={() => {
                            ask(template);
                          }}
                        >
                          Edit
                        </Button>
                      </div>
                    </li>
                  ))}
                </ul>
              )}
            </div>
            <div ref={editor} tabIndex={-1} className="min-w-0 scroll-mt-6 outline-none xl:sticky xl:top-6">
              <Panel title={editing === null ? 'New template' : `Edit ${topicName(editing.topic)}`}>
                <TemplateEditor
                  key={round}
                  template={editing}
                  taken={list.map((template) => template.topic)}
                  onEdited={setEdited}
                  saving={save.isPending}
                  failure={save.error?.message}
                  onSave={(draft) => {
                    save.mutate(draft);
                  }}
                  onCancel={() => {
                    ask(null);
                  }}
                />
              </Panel>
            </div>
          </div>
        )}
      </QueryStatus>
      {leavingFor === null ? null : (
        <ConfirmDialog
          title="Leave without saving?"
          detail="What you changed in this message is not saved and will be lost."
          confirm="Leave without saving"
          dismiss="Keep editing"
          danger
          onConfirm={() => {
            open(leavingFor.template);
          }}
          onClose={() => {
            setLeavingFor(null);
          }}
        />
      )}
    </>
  );
}
