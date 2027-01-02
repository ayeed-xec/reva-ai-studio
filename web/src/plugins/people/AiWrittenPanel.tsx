import { useQuery } from "@tanstack/react-query";
import { answerOf, studioApi } from "../../api/client";
import type { components } from "../../api/schema";
import { Panel } from "../../ui/Panel";
import { Table } from "../../ui/Table";

type StudentUsage = components["schemas"]["NotebookAiStudentUsage"];

function markedCells(student: StudentUsage): string {
  if (student.total === 0) {
    return "No cells yet";
  }
  const share = Math.round((student.ai_written / student.total) * 100);
  return `${String(student.ai_written)} of ${String(student.total)} (${String(share)}%)`;
}

export function AiWrittenPanel({
  batch,
  batchName,
}: {
  batch: string;
  batchName: string;
}) {
  const usage = useQuery({
    queryKey: ["chat", "notebook-ai", "usage", batch],
    queryFn: () =>
      answerOf(
        studioApi.GET("/api/chat/notebook-ai/batches/{batch}/usage", {
          params: { path: { batch } },
        }),
      ),
    retry: false,
  });
  if (usage.data === undefined) {
    return null;
  }
  return (
    <Panel
      title="AI-written notebook cells"
      description="Accepted AI code is counted by the server. Marked cells are reported by the student's notebook and are advisory only."
      flush
    >
      {usage.data.students.length === 0 ? (
        <p className="px-6 pb-4 text-sm text-muted">
          No student in this batch has used the notebook AI yet.
        </p>
      ) : (
        <Table
          caption={`AI-written notebook cells in ${batchName}`}
          rows={usage.data.students}
          rowKey={(student) => student.student_id}
          columns={[
            {
              header: "Student",
              cell: (student) => (
                <span className="grid">
                  <span className="font-medium text-ink">
                    {student.display_name}
                  </span>
                  <span className="font-mono text-muted">
                    {student.roll_number}
                  </span>
                </span>
              ),
            },
            {
              header: "AI code accepted",
              cell: (student) =>
                student.suggested === 0
                  ? "None suggested"
                  : `${String(student.accepted)} of ${String(student.suggested)} suggested`,
            },
            {
              header: "Marked cells",
              cell: markedCells,
            },
          ]}
          detail={(student) =>
            student.answers.length === 0 ? null : (
              <ul className="m-0 flex list-none flex-col gap-1 p-0 text-sm">
                {student.answers.map((answer) => (
                  <li key={`${answer.created_at}-${answer.question}`}>
                    <strong>{answer.question}</strong>{" "}
                    {answer.answer === "" ? "No answer" : answer.answer}
                  </li>
                ))}
              </ul>
            )
          }
        />
      )}
    </Panel>
  );
}
