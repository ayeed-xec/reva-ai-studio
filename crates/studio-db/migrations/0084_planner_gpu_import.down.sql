UPDATE planner_gpus SET role = 'research', in_service = false WHERE role::text = 'unassigned';

ALTER TYPE planner_gpu_role RENAME TO planner_gpu_role_with_unassigned;
CREATE TYPE planner_gpu_role AS ENUM ('student_lab', 'research', 'ai_answers');
ALTER TABLE planner_gpus ALTER COLUMN role TYPE planner_gpu_role USING role::text::planner_gpu_role;
DROP TYPE planner_gpu_role_with_unassigned;
