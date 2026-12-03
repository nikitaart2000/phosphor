import { useState } from 'react';
import { readEmvRecords } from '../../lib/api';
import type { EmvRecordDetails } from '../../lib/api';

interface Props {
  onBusyChange: (busy: boolean) => void;
}

export function EmvRecordsPanel({ onBusyChange }: Props) {
  const [busy, setBusy] = useState(false);
  const [details, setDetails] = useState<EmvRecordDetails | null>(null);
  const [error, setError] = useState('');

  async function read() {
    if (busy) return;
    setBusy(true);
    onBusyChange(true);
    setDetails(null);
    setError('');
    try {
      setDetails(await readEmvRecords());
    } catch (cause) {
      const message = typeof cause === 'string' ? cause
        : cause && typeof cause === 'object' ? Object.values(cause).find(v => typeof v === 'string')
        : undefined;
      setError(message || 'Could not read records. Check the card position and connection.');
    } finally {
      setBusy(false);
      onBusyChange(false);
    }
  }

  return (
    <section style={{ marginTop: 20, paddingTop: 12, borderTop: '1px solid var(--green-dim)' }}>
      <div style={{ color: 'var(--green-bright)', fontWeight: 600 }}>EMV RECORDS</div>
      <p style={{ color: 'var(--green-dim)', maxWidth: 680 }}>
        Keep this card on the reader. The client selects one application automatically.
        Reading uses GPO and may update card counters; no payment is submitted.
      </p>
      <button type="button" disabled={busy} onClick={read} style={{
        background: 'var(--bg-void)', color: 'var(--green-bright)',
        border: '2px solid var(--green-dim)', padding: '8px 16px',
        fontFamily: 'var(--font-mono)', cursor: busy ? 'wait' : 'pointer',
      }}>
        {busy ? '[ READING — HOLD CARD IN PLACE ]' : '[ READ RECORDS ]'}
      </button>
      <div role="status" aria-live="polite">
        {error && <p style={{ color: 'var(--amber)' }}>{error}</p>}
        {details && <>
          <p style={{ color: 'var(--amber)' }}>
            {details.partial ? 'Some commands failed; the available fields are shown below.'
              : 'Available fields from the selected application. This is not a complete card dump.'}
          </p>
          {Object.entries(details.fields).map(([name, value]) => (
            <div key={name} style={{ color: 'var(--green-dim)', overflowWrap: 'anywhere' }}>
              {name}: {value}
            </div>
          ))}
          <div style={{ marginTop: 16, color: 'var(--green-bright)' }}>
            RECORD QUERIES: {details.records.length}
          </div>
          <p style={{ color: 'var(--green-dim)' }}>
            Expand a query to inspect its tags. Retries and any log records read by the client
            are listed separately. This is not a map of all chip memory.
          </p>
          {details.records.length === 0 && <p>No READ RECORD exchanges were captured.</p>}
          {details.records.map((record, index) => (
            <details key={index} style={{ marginTop: 8, border: '1px solid var(--green-dim)', padding: 8 }}>
              <summary style={{ cursor: 'pointer', color: record.status === '9000' ? 'var(--green-bright)' : 'var(--amber)' }}>
                #{index + 1} · SFI {record.sfi} · Record {record.record} · {record.status ?? 'NO STATUS'} — {record.message}
              </summary>
              <div style={{ marginTop: 8, color: 'var(--green-dim)', overflowWrap: 'anywhere' }}>
                Application: {record.application ?? 'Not identified in trace'}
              </div>
              {record.parse_error && <p style={{ color: 'var(--amber)' }}>Tag decoding: {record.parse_error}</p>}
              {record.tags.length > 0 && <div style={{ overflowX: 'auto', marginTop: 8 }}>
                <table style={{ width: '100%', borderCollapse: 'collapse', textAlign: 'left' }}>
                  <thead><tr><th>Tag</th><th>Meaning</th><th>Bytes</th><th>Value</th></tr></thead>
                  <tbody>{record.tags.map((tag, tagIndex) => (
                    <tr key={tagIndex} style={{ borderTop: '1px solid var(--green-ghost)' }}>
                      <td style={{ padding: '6px', paddingLeft: 6 + tag.depth * 12 }}>{tag.tag}</td>
                      <td style={{ padding: 6 }}>{tag.name}</td>
                      <td style={{ padding: 6 }}>{tag.length}</td>
                      <td style={{ padding: 6, overflowWrap: 'anywhere', maxWidth: 320 }}>{tag.value}</td>
                    </tr>
                  ))}</tbody>
                </table>
              </div>}
            </details>
          ))}
          <p style={{ color: 'var(--green-dim)' }}>
            These details are temporary and are not included when saving the application directory.
          </p>
        </>}
      </div>
    </section>
  );
}
