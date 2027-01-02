import { useId, type ReactNode } from 'react';
import { TextInput } from '../../ui/Field';
import { SettingRow } from '../../ui/SettingRow';

interface SettingControl {
  'aria-label': string;
  'aria-describedby': string | undefined;
  'aria-invalid': boolean;
}

interface SettingFieldProps {
  title: string;
  label?: string;
  detail?: string;
  error?: string | undefined;
  children: (control: SettingControl) => ReactNode;
}

export function SettingField({ title, label = title, detail, error, children }: SettingFieldProps) {
  const id = useId();
  const described = [detail === undefined ? null : `${id}-detail`, error === undefined ? null : `${id}-error`]
    .filter((part) => part !== null)
    .join(' ');
  return (
    <SettingRow title={title} detail={detail === undefined ? undefined : <span id={`${id}-detail`}>{detail}</span>}>
      <div className="flex w-full flex-col gap-2">
        {children({
          'aria-label': label,
          'aria-describedby': described === '' ? undefined : described,
          'aria-invalid': error !== undefined,
        })}
        {error === undefined ? null : (
          <p id={`${id}-error`} className="text-xs font-medium text-err">
            {error}
          </p>
        )}
      </div>
    </SettingRow>
  );
}

interface WholeSettingProps {
  title: string;
  label?: string;
  detail: string;
  value: string;
  error: string | undefined;
  onChange: (value: string) => void;
}

export function WholeSetting({ value, onChange, ...row }: WholeSettingProps) {
  return (
    <SettingField {...row}>
      {(control) => (
        <TextInput
          {...control}
          inputMode="numeric"
          value={value}
          onChange={(event) => {
            onChange(event.target.value);
          }}
        />
      )}
    </SettingField>
  );
}
