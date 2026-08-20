import { MONO, type Vals } from '../derive';
import { Hov } from '../ui';

/**
 * One board record, exactly as it was stored.
 *
 * Nothing here is decoded, and that is the entire point of the screen. A
 * decision is a wall of hex whichever way you look at it; the only fields
 * anyone can read are the ones that were never private, and seeing those two
 * facts side by side is the demonstration. Parsing our own posts back into
 * fields here would quietly undo the claim the screen exists to make -- and it
 * would be this device doing it, which is worse, because it is the one device
 * that could.
 *
 * The author is shown whole and labelled for what it is. On a like submission
 * it is a per-pair pseudonym, so it names nobody; nothing on this screen looks
 * it up, here or anywhere else.
 */
export default function RecordInspector({ v }: { v: Vals }) {
  const label = (t: string) => (
    <div style={{ fontFamily: MONO, fontSize: '9.5px', letterSpacing: '.12em', color: '#6E6960' }}>{t}</div>
  );

  return (
    <div
      onClick={v.closeRecord}
      style={{
        position: 'fixed',
        inset: 0,
        zIndex: 55,
        background: 'rgba(12,11,10,.58)',
        display: 'flex',
        alignItems: 'flex-start',
        justifyContent: 'center',
        padding: '36px 20px',
        overflow: 'auto',
        animation: 'noticeIn 160ms ease-out',
      }}
    >
      <div
        onClick={(e) => e.stopPropagation()}
        style={{
          width: '720px',
          maxWidth: '100%',
          margin: 'auto 0',
          background: '#171614',
          border: '1px solid #2C2A26',
          borderRadius: '5px',
          boxShadow: '0 26px 70px rgba(0,0,0,.5)',
          display: 'flex',
          flexDirection: 'column',
          maxHeight: 'calc(100vh - 72px)',
          overflow: 'hidden',
        }}
      >
        <div
          style={{
            padding: '18px 20px 16px',
            borderBottom: '1px solid #2C2A26',
            display: 'flex',
            alignItems: 'flex-start',
            justifyContent: 'space-between',
            gap: '16px',
          }}
        >
          <div>
            <div style={{ fontFamily: MONO, fontSize: '10px', letterSpacing: '.14em', color: '#8E877B' }}>
              RECORD {v.rec.seq} · AS STORED
            </div>
            <div style={{ display: 'flex', alignItems: 'center', gap: '9px', marginTop: '7px' }}>
              <span
                style={{ width: '7px', height: '7px', borderRadius: '50%', background: v.rec.kindColor }}
              />
              <span style={{ fontFamily: MONO, fontSize: '19px', color: v.rec.kindColor }}>{v.rec.kind}</span>
            </div>
          </div>
          <Hov
            onClick={v.closeRecord}
            style={{
              flex: '0 0 auto',
              width: '28px',
              height: '28px',
              border: '1px solid #2C2A26',
              borderRadius: '3px',
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'center',
              cursor: 'pointer',
              color: '#8E877B',
              fontSize: '15px',
            }}
            hover={{ borderColor: '#5A554C', color: '#EDE7DB' }}
          >
            ×
          </Hov>
        </div>

        <div style={{ flex: 1, overflowY: 'auto', padding: '18px 20px 22px' }}>
          <div
            style={{
              display: 'grid',
              gridTemplateColumns: 'repeat(auto-fit,minmax(150px,1fr))',
              gap: '14px 18px',
            }}
          >
            <div>
              {label('SEQUENCE')}
              <div style={{ fontFamily: MONO, fontSize: '14px', color: '#EDE7DB', marginTop: '3px' }}>
                {v.rec.seq}
              </div>
            </div>
            <div>
              {label('POSTED')}
              <div style={{ fontFamily: MONO, fontSize: '14px', color: '#EDE7DB', marginTop: '3px' }}>
                {v.rec.time}
              </div>
            </div>
            <div>
              {label('SIZE')}
              <div style={{ fontFamily: MONO, fontSize: '14px', color: '#EDE7DB', marginTop: '3px' }}>
                {v.rec.bytes}
              </div>
            </div>
            <div>
              {label('FRESHNESS')}
              <div style={{ fontFamily: MONO, fontSize: '12.5px', color: '#B9B2A5', marginTop: '5px' }}>
                {v.rec.fresh}
              </div>
            </div>
          </div>

          <div style={{ marginTop: '18px' }}>
            {label('AUTHOR — A PSEUDONYM, NOT A PERSON')}
            <div
              style={{
                fontFamily: MONO,
                fontSize: '12.5px',
                color: '#B9B2A5',
                marginTop: '5px',
                wordBreak: 'break-all',
                lineHeight: 1.6,
              }}
            >
              {v.rec.author}
            </div>
          </div>
          <div style={{ marginTop: '13px' }}>
            {label('PAIR')}
            <div
              style={{
                fontFamily: MONO,
                fontSize: '12.5px',
                color: '#7C7568',
                marginTop: '5px',
                wordBreak: 'break-all',
                lineHeight: 1.6,
              }}
            >
              {v.rec.pair}
            </div>
          </div>
          <div style={{ marginTop: '13px' }}>
            {label('RECORD HASH')}
            <div
              style={{
                fontFamily: MONO,
                fontSize: '12.5px',
                color: '#7C7568',
                marginTop: '5px',
                wordBreak: 'break-all',
                lineHeight: 1.6,
              }}
            >
              {v.rec.hash}
            </div>
          </div>

          <div
            style={{
              display: 'flex',
              alignItems: 'baseline',
              justifyContent: 'space-between',
              gap: '12px',
              marginTop: '22px',
              borderTop: '1px solid #2C2A26',
              paddingTop: '15px',
            }}
          >
            {label('PAYLOAD — RAW BYTES, NOT DECODED')}
          </div>
          <div style={{ fontSize: '12.5px', color: '#9A9285', marginTop: '8px', maxWidth: '620px' }}>
            {v.rec.note}
          </div>

          <div style={{ display: 'flex', flexDirection: 'column', gap: '2px', marginTop: '14px' }}>
            <div
              style={{
                border: '1px solid #201F1C',
                borderRadius: '3px',
                padding: '9px 11px',
                background: '#131211',
              }}
            >
              <div style={{ display: 'flex', alignItems: 'baseline', gap: '10px', flexWrap: 'wrap' }}>
                <span style={{ fontFamily: MONO, fontSize: '11px', color: '#6E6960' }}>{v.rec.offset}</span>
                <span style={{ fontFamily: MONO, fontSize: '12.5px', color: '#EDE7DB' }}>{v.rec.name}</span>
                <span style={{ fontFamily: MONO, fontSize: '11px', color: '#7C7568' }}>{v.rec.len}</span>
                <span style={{ fontSize: '11px', color: '#6E6960', fontStyle: 'italic' }}>
                  every byte, in the order it arrived
                </span>
              </div>
              <div
                style={{
                  fontFamily: MONO,
                  fontSize: '11.5px',
                  color: '#8E877B',
                  marginTop: '6px',
                  lineHeight: 1.75,
                  wordBreak: 'break-all',
                }}
              >
                {v.rec.hex ??
                  (v.rec.hexPending
                    ? 'reading…'
                    : 'This device no longer holds the bytes for this record — it keeps the most recent few hundred, and this one has aged out. It is not fetched again from the board.')}
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
