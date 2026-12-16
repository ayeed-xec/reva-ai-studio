import { useQuery } from "@tanstack/react-query";
import { answerOf, studioApi } from "../../api/client";
import type { components } from "../../api/schema";
import { Panel } from "../../ui/Panel";
import { Table } from "../../ui/Table";

type StudentUsage = components["schemas"]["NotebookAiStudentUsage"];

function share(student: StudentUsage): string {
  if (student.total === 0) {
    return "No cells yet";
  }
  return `${String(Math.round((student.ai_written / student.total) * 100))}%`;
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
    <Panel title="AI-written notebook cells" flush>
      <div className="p-4">
        {usage.data.students.length === 0 ? (
          <p className="text-sm text-muted">
            No student in this batch has used the notebook AI yet.
          </p>
        ) : (
          <>
            <p className="mb-2 text-sm text-muted">
              Accepted AI code is counted by the server. Marked cells are
              reported by the student&apos;s notebook and are advisory only.
            </p>
            <Table
              caption={`AI-written notebook cells in ${batchName}`}
              rows={usage.data.students}
              rowKey={(student) => student.student_id}
              columns={[
                {
                  header: "Student",
                  cell: (student) =>
                    `${student.display_name} (${student.roll_number})`,
                },
                {
                  header: "AI code accepted",
                  cell: (student) =>
                    `${String(student.accepted)} of ${String(student.suggested)} suggested`,
                  numeric: true,
                },
                {
                  header: "Marked cells (reported by notebook)",
                  cell: (student) =>
                    `${String(student.ai_written)} of ${String(student.total)} (${share(student)})`,
                  numeric: true,
                },
                {
                  header: "Answers",
                  cell: (student) => String(student.answers.length),
                  numeric: true,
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
          </>
        )}
      </div>
    </Panel>
  );
}
