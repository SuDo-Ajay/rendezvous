import { MONO } from '../derive';

/**
 * The honest answer while a fact is still arriving.
 *
 * Which screen belongs here is decided by three facts, and one of them comes off
 * the board. Guessing before it lands is what makes a returning user watch their
 * own profile setup appear and then vanish, so this holds the same overlay the
 * next screen will use, with only the line that all of them start with.
 */
export default function Loading() {
  return (
    <div
      style={{
        position: 'fixed',
        inset: 0,
        background: '#EFEBE3',
        zIndex: 50,
        overflow: 'auto',
        display: 'flex',
        alignItems: 'flex-start',
        justifyContent: 'center',
        padding: '40px 20px',
      }}
    >
      <div style={{ width: '560px', maxWidth: '100%', margin: 'auto 0' }}>
        <div style={{ fontFamily: MONO, fontSize: '10.5px', letterSpacing: '.16em', color: '#8B8375' }}>
          RENDEZVOUS
        </div>
      </div>
    </div>
  );
}
