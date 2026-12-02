import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';
import { useToasts } from '../../ui/toasts';
import { saveTemplate, templatesQuery, type NotificationTemplate } from './api';
import { TemplateEditor } from './TemplateEditor';

export default function TemplatesPage() {
  const templates = useQuery(templatesQuery);
  const queryClient = useQueryClient();
  const showToast = useToasts((state) => state.show);
  const [editing, setEditing] = useState<NotificationTemplate | null>(null);
  const save = useMutation({
    mutationFn: saveTemplate,
    onSuccess: async (saved) => {
      setEditing(null);
      showToast(`Saved the template for ${saved.topic}.`, 'ok');
      await queryClient.invalidateQueries({ queryKey: templatesQuery.queryKey });
    },
  });

  return (
    <>
      <PageHead
        title="Notification templates"
        subtitle="What people receive for each topic a plugin sends. A topic with no template is retried until one is written here."
      />
      <QueryStatus query={templates} loading="Loading the templates" failure="The templates could not be loaded">
        {(list) => (
          <>
            {list.length === 0 ? (
              <EmptyState
                title="No templates yet"
                detail="Write the first one below. Notifications for a topic wait until its template exists."
              />
            ) : (
              <Table
                caption="Notification templates"
                rows={list}
                rowKey={(template) => template.topic}
                columns={[
                  { header: 'Topic', cell: (template) => <span className="font-mono">{template.topic}</span> },
                  { header: 'Subject', cell: (template) => template.subject },
                  {
                    header: 'Last changed',
                    cell: (template) => new Date(template.updated_at).toLocaleString(),
                  },
                  {
                    header: 'Edit',
                    cell: (template) => (
                      <Button
                        aria-label={`Edit ${template.topic}`}
                        onClick={() => {
                          save.reset();
                          setEditing(template);
                        }}
                      >
                        Edit
                      </Button>
                    ),
                  },
                ]}
              />
            )}
            <Panel title={editing === null ? 'New template' : `Edit ${editing.topic}`}>
              <TemplateEditor
                key={editing?.topic ?? 'new'}
                template={editing}
                saving={save.isPending}
                failure={save.error?.message}
                onSave={(draft) => {
                  save.mutate(draft);
                }}
                onCancel={() => {
                  save.reset();
                  setEditing(null);
                }}
              />
            </Panel>
          </>
        )}
      </QueryStatus>
    </>
  );
}
