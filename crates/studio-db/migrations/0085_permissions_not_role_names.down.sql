DELETE FROM role_permissions
WHERE permission IN ('people.teach', 'compute.research', 'compute.research_finetune');
