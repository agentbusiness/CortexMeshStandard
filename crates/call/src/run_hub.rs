use tokio::sync::mpsc;

use super::carry::Reach;
use super::{
    CONTROL_WATCH, HubCommand, HubState, LINK_WATCH, PACE_WATCH, carry_ended, close_hub, connect_forwarder, connect_peers, flush_inputs, forward_audio, forward_carried, forward_down,
    forward_keyframe, forward_members, forward_up, forward_video, our_participants_changed, pace_links, peer_absent, peer_audio, peer_control, peer_down, peer_key, peer_key_again, peer_keyframe,
    peer_large, peer_participants, peer_unreachable, peer_up, peer_video, room_changed, route_peers, seat_audio, seat_companion, seat_control, seat_control_answer, seat_control_end, seat_gone,
    seat_hello, seat_input, seat_joined, seat_keyframe, seat_large, seat_signal, seat_state, seat_video, still_here, watch_control, watch_links,
};

/// One call's media on this computer, until nobody is in the call here any more: every command (the
/// app's word that its room moved among them), one at a time.
pub(super) async fn run_hub(mut state: HubState, mut commands: mpsc::Receiver<HubCommand>) {
    let mut watch = tokio::time::interval(CONTROL_WATCH);
    watch.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut links = tokio::time::interval(LINK_WATCH);
    links.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut pace = tokio::time::interval(PACE_WATCH);
    pace.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    state.names = state.calls.rooms.names().await.unwrap_or_default();
    our_participants_changed(&mut state);
    connect_peers(&mut state);
    connect_forwarder(&mut state);
    while still_here(&state) {
        tokio::select! {
            command = commands.recv() => {
                let Some(command) = command else { break };
                match command {
                    HubCommand::SeatJoined { id, who, out } => seat_joined(&mut state, id, who, out),
                    HubCommand::SeatGone { id, who } => seat_gone(&mut state, id, &who),
                    HubCommand::SeatHello { who, decodes } => seat_hello(&mut state, &who, decodes),
                    HubCommand::SeatState { who, muted, camera, screen } => seat_state(&mut state, &who, muted, camera, screen),
                    HubCommand::SeatCompanion { who, on } => seat_companion(&mut state, &who, on),
                    HubCommand::SeatAudio { source, pcm } => seat_audio(&mut state, &source, &pcm),
                    HubCommand::SeatVideo { source, frame, screen } => seat_video(&mut state, &source, frame, screen),
                    HubCommand::SeatControl { who, to, action } => seat_control(&mut state, &who, &to, action),
                    HubCommand::SeatControlAnswer { who, to, allow } => seat_control_answer(&mut state, &who, &to, allow),
                    HubCommand::SeatControlEnd { who } => seat_control_end(&mut state, &who),
                    HubCommand::SeatInput { who, event } => seat_input(&mut state, &who, &event),
                    HubCommand::SeatSignal { who, data } => seat_signal(&mut state, &who, data),
                    HubCommand::SeatKeyframe { who, index, screen } => seat_keyframe(&state, &who, index, screen),
                    HubCommand::PeerUp { node, hub, participants, companions, decodes, wire } => peer_up(&mut state, node, hub, participants, companions, decodes, wire),
                    HubCommand::PeerUnreachable { node } => peer_unreachable(&mut state, &node),
                    HubCommand::PeerAbsent { node } => peer_absent(&mut state, &node),
                    HubCommand::SeatLarge { who, indexes } => seat_large(&mut state, &who, &indexes),
                    HubCommand::PeerLarge { node, generation, participants } => peer_large(&mut state, &node, generation, participants),
                    HubCommand::Linked { node, answer } => {
                        let _ = answer.send(match state.peers.get(&node) {
                            None => Reach::Not,
                            Some(peer) if peer.way.direct().is_some() => Reach::Direct,
                            Some(_) => Reach::Carried,
                        });
                    }
                    HubCommand::PeerDown { node, generation } => peer_down(&mut state, &node, generation),
                    HubCommand::PeerPeople { node, generation, participants, companions, decodes } => peer_participants(&mut state, &node, generation, participants, companions, decodes),
                    HubCommand::PeerKeyframe { node, source, screen } => peer_keyframe(&state, &node, &source, screen),
                    HubCommand::PeerControl { node, generation, line } => peer_control(&mut state, &node, generation, line),
                    HubCommand::PeerAudio { node, generation, datagram } => peer_audio(&mut state, &node, generation, &datagram),
                    HubCommand::PeerVideo { node, generation, index, key, layer, timestamp, config, chunk, screen } => peer_video(&mut state, &node, generation, index, key, layer, timestamp, config, chunk, screen),
                    HubCommand::DialDone { node } => {
                        state.dialing.remove(&node);
                        connect_peers(&mut state);
                    }
                    HubCommand::PeerKey { node, generation, seal, sign } => peer_key(&mut state, &node, generation, &seal, &sign),
                    HubCommand::PeerKeyAgain { node, generation } => peer_key_again(&state, &node, generation),
                    HubCommand::ForwardUp { connection, control, control_in } => forward_up(&mut state, connection, control, control_in),
                    HubCommand::ForwardDown { generation } => forward_down(&mut state, generation),
                    HubCommand::ForwardMembers { generation, members } => forward_members(&mut state, generation, members),
                    HubCommand::ForwardCarried { generation, node, line } => forward_carried(&mut state, generation, &node, line),
                    HubCommand::CarryEnded { node, id, again } => carry_ended(&mut state, &node, id, again),
                    HubCommand::ForwardKeyframe { generation, place, screen } => forward_keyframe(&state, generation, place, screen),
                    HubCommand::ForwardAudio { generation, datagram } => forward_audio(&mut state, generation, &datagram),
                    HubCommand::ForwardVideo { generation, slot, kind, place, layer, key, counter, sealed, signature } => forward_video(&mut state, generation, slot, kind, place, layer, key, counter, &sealed, &signature),
                    HubCommand::ForwardDialDone => {
                        state.forward_dialing = false;
                        connect_forwarder(&mut state);
                    }
                    HubCommand::RoomChanged { members } => room_changed(&mut state, members).await,
                }
            }
            // Only while someone controls a screen shared here, or someone here controls one there.
            _ = watch.tick(), if !state.grants.is_empty() || !state.controlling.is_empty() => {
                watch_control(&mut state);
                flush_inputs(&mut state);
            }
            // Only while another computer is in the call.
            _ = pace.tick(), if !state.peers.is_empty() => pace_links(&mut state),
            _ = links.tick(), if !state.peers.is_empty() => {
                watch_links(&mut state);
                route_peers(&mut state);
            }
        }
    }
    close_hub(state);
}
