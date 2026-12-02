import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { permissionLabels } from '../src/plugins/access/permissionLabels';

const cratesRoot = fileURLToPath(new URL('../../crates', import.meta.url));
const testingDirectories = new Set(['tests', 'studio-sample']);

function rustSources(directory: string): string[] {
  return readdirSync(directory, { withFileTypes: true }).flatMap((entry) => {
    if (testingDirectories.has(entry.name)) {
      return [];
    }
    const full = join(directory, entry.name);
    if (entry.isDirectory()) {
      return entry.name === 'target' ? [] : rustSources(full);
    }
    return entry.name.endsWith('.rs') ? [full] : [];
  });
}

function declaredPermissions(): string[] {
  const declared = rustSources(cratesRoot).flatMap((file) =>
    [...readFileSync(file, 'utf8').matchAll(/Permission::new\("([a-z_]+\.[a-z_]+)"\)/g)].map((match) => match[1] ?? ''),
  );
  return [...new Set(declared)].sort();
}

describe('permission labels', () => {
  it('give_every_permission_a_plain_label_and_a_group', () => {
    const declared = declaredPermissions();
    expect(declared.length).toBeGreaterThan(20);
    expect(declared.filter((key) => permissionLabels[key] === undefined)).toEqual([]);
  });

  it('label_the_cluster_console_as_full_control_of_the_gpu_cluster', () => {
    const cluster = Object.entries(permissionLabels).filter(([key]) => key.startsWith('clusterops.'));
    expect(cluster).toHaveLength(3);
    for (const [, label] of cluster) {
      expect(label.group).toBe('Cluster');
      expect(label.fullControl).toBe(true);
      expect(label.label).toMatch(/^Full control of the GPU cluster/);
    }
  });
});
