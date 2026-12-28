/** A model's code, with the name people know it by in brackets behind it, which is not part of what is typed. */
export function ModelField({ id, value, soldAs, onChange }: { id: string; value: string; soldAs: string; onChange: (value: string) => void }) {
  return (
    <div className="model-field">
      <input id={id} className="field" maxLength={80} autoComplete="off" spellCheck={false} value={value} aria-describedby={soldAs ? `${id}-sold` : undefined} onChange={(event) => onChange(event.target.value)} />
      {soldAs && (
        <span className="model-sold">
          {/* As wide as what is typed. */}
          <span aria-hidden="true">{value}</span>
          <span id={`${id}-sold`}>({soldAs})</span>
        </span>
      )}
    </div>
  );
}
