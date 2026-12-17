/**
 * settings.mesh@1 — joining computers. An invitation (one hour, used once) to copy for another
 * computer, a box to paste one into, this app's models that another app on this computer serves
 * now, and the other computers, one line each: whether it is reachable, its name, its apps, its
 * chip, memory and models, how it is reached, whether it may work here, Remove. Every name shown
 * is one a card declares (`card.app`, else `card.software`); nothing is known of any app here.
 */

import { useState } from 'react';
import { definePlugin, errorMessage, useClient, useHost, useNow, useQuery } from '@cortex/sdk';
import './mesh.css';

interface Member { node: string; name: string; added_ms: number; by: string; local?: boolean }
interface ModelCard { plugin: string; model_id: string; variant: string; tags?: string[] }
interface Card { software: string; app?: string; chip: string; memory_bytes: number; models?: ModelCard[]; serving?: object | null }
interface Peer { member: Member; card?: Card | null; reachable: boolean; path: string; rtt_ms: number; computer?: string }
interface PairCode { code: string; expires_ms: number; invitation: string }
interface Network { id: string; founder: string; founded_ms: number; members: number }
interface Handed { plugin: string; tags?: string[]; node: string; software?: string; served_by?: string; model_id?: string }
interface Status { node: string; name: string; reachable: number; network?: Network | null; pairing?: PairCode | null; allowed: string[]; handed?: Handed[] }

function gb(bytes: number): string {
  const value = bytes / (1024 * 1024 * 1024);
  return `${value < 10 ? value.toFixed(1).replace(/\.0$/, '') : Math.round(value)} GB`;
}

/** The app as its card names it. */
function appName(card?: Card | null): string {
  return card?.app || card?.software || '';
}

function where(path: string): string {
  if (path === 'lan') return 'LAN';
  if (path === 'relay') return 'RELAY';
  if (path === 'direct') return 'DIRECT';
  if (path === 'passed') return 'PASSED ON';
  return '';
}

/** One computer: its apps on the network, together (Remove and the switch take it as a whole). */
interface Computer { key: string; name: string; here: boolean; serves: boolean; peers: Peer[] }

/** The members by the machine key the membership log ties them to; a member the log ties to none
 *  is a computer of its own. Here first, then the reachable, model servers first, then by name. */
function byComputer(peers: Peer[]): Computer[] {
  const groups = new Map<string, Computer>();
  for (const peer of peers) {
    const key = peer.member.local ? 'here' : peer.computer || `node:${peer.member.node}`;
    let group = groups.get(key);
    if (!group) {
      group = { key, name: peer.member.name, here: Boolean(peer.member.local), serves: false, peers: [] };
      groups.set(key, group);
    }
    group.serves ||= Boolean(peer.card?.serving);
    group.peers.push(peer);
  }
  const rank = (computer: Computer) =>
    (computer.here ? 0 : computer.peers.some((peer) => peer.reachable) ? 1 : 2) * 2 + (computer.serves ? 0 : 1);
  return [...groups.values()].sort((a, b) => rank(a) - rank(b) || a.name.localeCompare(b.name));
}

function MeshPanel() {
  const client = useClient();
  const host = useHost();
  const status = useQuery<Status>('mesh.status', (c) => c.call('mesh.status', {}), { topics: ['mesh.changed', 'plugin.swapped'] });
  const peers = useQuery<{ peers: Peer[] }>('mesh.peers', (c) => c.call('mesh.peers', {}), { topics: ['mesh.changed'] });
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [token, setToken] = useState('');
  const [copied, setCopied] = useState(false);
  const now = useNow(1000, Boolean(status.data?.pairing));

  const run = async (what: string, work: () => Promise<string | void>) => {
    setBusy(what);
    setError(null);
    try {
      const said = await work();
      if (said) host.notify(said);
    } catch (cause) {
      setError(errorMessage(cause));
    } finally {
      setBusy(null);
      await Promise.all([status.refresh(), peers.refresh()]);
    }
  };

  const data = status.data;
  if (status.error && !data) {
    return (
      <section className="cx-mesh" data-build={__CORTEX_BUILD__}>
        <p className="cx-mesh-note">Joining computers is not available: {status.error}</p>
      </section>
    );
  }
  if (!data) return null;
  const pairing = data.pairing && data.pairing.expires_ms > now ? data.pairing : null;
  const minutesLeft = pairing ? Math.max(1, Math.round((pairing.expires_ms - now) / 60000)) : 0;
  const all = peers.data?.peers ?? [];
  const byNode = new Map(all.map((peer) => [peer.member.node, peer]));
  const others = all.filter((peer) => peer.member.node !== data.node);
  const computers = byComputer(others);
  const allowed = new Set(data.allowed);
  const handed = data.handed ?? [];

  const invite = () => void run('pair', async () => {
    const code = pairing ?? (await client.call<PairCode>('mesh.pair.start', {}));
    try {
      await navigator.clipboard?.writeText(code.invitation);
      setCopied(true);
      return 'Invitation copied: paste it on the other computer';
    } catch {
      return 'Invitation ready below: copy it to the other computer';
    }
  });

  return (
    <section className="cx-mesh" data-build={__CORTEX_BUILD__}>
      <div className="cx-mesh-grid">
        <span className="ap">This computer</span>
        <span className="t">{data.name}</span>
        <span />

        <span className="ap">Network</span>
        {data.network ? (
          <>
            <span className="v">started by {data.network.founder} on {new Date(data.network.founded_ms).toLocaleDateString()} · {data.reachable} of {others.length} other{others.length === 1 ? '' : 's'} reachable</span>
            <button type="button" className="detent tiny warn" data-action="leave" disabled={busy !== null} onClick={() => void run('leave', async () => { await client.call('mesh.leave', {}); return 'Left the network'; })}>Leave the network</button>
          </>
        ) : (
          <>
            <span className="v faint">none yet: make an invitation, or join with one</span>
            <span />
          </>
        )}

        {handed.length > 0 && (
          <>
            <span className="ap">Models</span>
            <span className="v">{handed.map((one) => {
              const by = appName(byNode.get(one.node)?.card) || one.software || one.node;
              return `${(one.tags ?? []).join(', ') || one.plugin}: served by ${by}${one.model_id ? ` (${one.model_id})` : ''}`;
            }).join(' · ')}</span>
            <span />
          </>
        )}

        <span className="ap">Add a computer</span>
        <span className="cx-mesh-cell">
          <button type="button" className="detent tiny send" data-action="pair" disabled={busy !== null} onClick={invite}>{pairing ? (copied ? 'Copy the invitation again' : 'Copy the invitation') : 'Make an invitation'}</button>
          {pairing && <span className="v faint">good for {minutesLeft} min, one computer</span>}
        </span>
        {pairing ? <button type="button" className="detent tiny" disabled={busy !== null} onClick={() => void run('cancel', async () => { await client.call('mesh.pair.cancel', {}); setCopied(false); })}>Withdraw</button> : <span />}
        <span />
        {pairing ? (
          <div className="cx-mesh-inv" data-testid="invitation">{pairing.invitation}</div>
        ) : (
          <span className="cx-mesh-note">Paste it on the other computer, in its Settings → Mesh.</span>
        )}
        <span />

        <span className="ap">Join</span>
        <span className="cx-mesh-cell cx-mesh-join">
          <label className="field cx-mesh-field"><input value={token} placeholder="paste an invitation from another computer" aria-label="Invitation" onChange={(event) => setToken(event.target.value)} /></label>
          <button type="button" className="detent tiny send" data-action="join" disabled={busy !== null || !token.trim()} onClick={() => void run('join', async () => {
            const member = await client.call<Member>('mesh.pair.join', { code: token.trim() });
            setToken('');
            return `Joined as ${member.name}`;
          })}>{busy === 'join' ? 'Joining…' : 'Join'}</button>
        </span>
      </div>

      {computers.length > 0 && (
        <div className="cx-mesh-members">
          <div className="cx-mesh-members-head">
            <span className="ap">Computers</span>
            <span className="grow" />
            <span className="ap faint">{computers.filter((computer) => computer.peers.some((peer) => peer.reachable)).length} of {computers.length} reachable</span>
          </div>
          <ul className="cx-mesh-list">
            {computers.map((computer) => {
              const live = computer.peers.filter((peer) => peer.reachable);
              const card = live.find((peer) => peer.card)?.card ?? computer.peers.find((peer) => peer.card)?.card ?? null;
              const apps = [...new Set(live.map((peer) => appName(peer.card)).filter(Boolean))];
              const away = computer.peers.length - live.length;
              const models = [...new Set(live.flatMap((peer) => (peer.card?.models ?? []).map((model) => model.variant || model.model_id)))];
              const best = live.reduce<Peer | undefined>((a, b) => (!a || (b.rtt_ms || 9999) < (a.rtt_ms || 9999) ? b : a), undefined);
              const detail = live.length && card ? [card.chip, gb(card.memory_bytes), models.join(', ')].filter(Boolean).join(' · ') : 'not reachable now';
              const works = computer.peers.every((peer) => allowed.has(peer.member.node));
              return (
                <li key={computer.key} className={`cx-mesh-row${live.length ? '' : ' away'}${computer.serves ? ' server' : ''}`}
                  title={[computer.name, apps.join(', '), detail, away ? `${away} app${away === 1 ? '' : 's'} not reachable` : ''].filter(Boolean).join(' · ')}>
                  <span className={`cx-mesh-pip${live.length ? ' on' : ''}`} aria-hidden />
                  <span className="cx-mesh-row-name">{computer.here ? 'This computer' : computer.name}</span>
                  <span className="ap cx-mesh-row-app">{apps.join(' · ')}{away && live.length ? <span className="faint"> +{away}</span> : null}</span>
                  <span className="cx-mesh-row-detail">{detail}</span>
                  <span className="ap faint cx-mesh-row-where">{best ? [where(best.path), best.rtt_ms ? `${best.rtt_ms} MS` : ''].filter(Boolean).join(' · ') : ''}</span>
                  {computer.here ? <span /> : (
                    <button type="button" className="sw" data-action="allow" aria-pressed={works} disabled={busy !== null}
                      aria-label={`${computer.name} may work on this computer`} title="May work on this computer"
                      onClick={() => void run('allow', async () => {
                        for (const peer of computer.peers) await client.call('mesh.allow', { node: peer.member.node, allowed: !works });
                      })} />
                  )}
                  {computer.here ? <span /> : (
                    <button type="button" className="detent tiny warn cx-mesh-row-remove" data-action="revoke" disabled={busy !== null} aria-label={`Remove ${computer.name}`}
                      onClick={() => void run('revoke', async () => {
                        // Removing one app takes its whole computer out; a member the log ties to
                        // no computer goes on its own.
                        for (const peer of computer.peers) {
                          try { await client.call('mesh.revoke', { node: peer.member.node }); } catch { /* already gone with its computer */ }
                        }
                        return `${computer.name} removed`;
                      })}>Remove</button>
                  )}
                </li>
              );
            })}
          </ul>
        </div>
      )}

      {error && <p className="inline-error">{error}</p>}
    </section>
  );
}

export default definePlugin({ slot: 'settings.mesh@1', component: MeshPanel });
