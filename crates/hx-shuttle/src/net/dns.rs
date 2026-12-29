//! Sends DNS queries to the server, and reads them for whoever shows them.

use std::io;
use std::net::IpAddr;
use std::time::Duration;

use smoltcp::wire::{DnsPacket, DnsQuestion, DnsRcode, DnsRecord, DnsRecordData};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::activity::DnsAnswer;
use crate::mux::Mux;
use crate::protocol::Target;

const QUERY_TIMEOUT: Duration = Duration::from_secs(15);

/// The answer to `query`. An error means that the program gets none.
///
/// # Errors
///
/// Fails when the server helper is gone, or none of its resolvers answers.
pub async fn resolve(mux: &Mux, query: &[u8]) -> io::Result<Vec<u8>> {
    let ask = async {
        let mut stream = mux.open(Target::DnsQuery).await?;
        let len = u16::try_from(query.len()).map_err(io::Error::other)?;
        stream.write_u16(len).await?;
        stream.write_all(query).await?;
        stream.flush().await?;
        let len = stream.read_u16().await?;
        let mut answer = vec![0; len.into()];
        stream.read_exact(&mut answer).await?;
        stream.shutdown().await?;
        if answer.is_empty() {
            return Err(io::Error::other("the server's resolver did not answer"));
        }
        Ok(answer)
    };
    tokio::time::timeout(QUERY_TIMEOUT, ask).await?
}

/// The name and the type of record that `query` asks for.
#[must_use]
pub fn parse_question(query: &[u8]) -> Option<(String, String)> {
    let packet = DnsPacket::new_checked(query).ok()?;
    let (_, question) = DnsQuestion::parse(packet.payload()).ok()?;
    let mut name = String::new();
    for label in packet.parse_name(question.name) {
        if !name.is_empty() {
            name.push('.');
        }
        name.extend(label.ok()?.iter().map(|byte| match byte {
            b'!'..=b'~' => char::from(*byte),
            _ => '?',
        }));
    }
    if name.is_empty() {
        name.push('.');
    }
    Some((name, record_type(question.type_.into())))
}

fn record_type(number: u16) -> String {
    let name = match number {
        1 => "A",
        2 => "NS",
        5 => "CNAME",
        6 => "SOA",
        12 => "PTR",
        15 => "MX",
        16 => "TXT",
        28 => "AAAA",
        33 => "SRV",
        64 => "SVCB",
        65 => "HTTPS",
        255 => "ANY",
        _ => return format!("TYPE{number}"),
    };
    name.into()
}

/// What `answer` says.
#[must_use]
pub fn parse_answer(answer: &[u8]) -> DnsAnswer {
    let Ok(packet) = DnsPacket::new_checked(answer) else {
        return DnsAnswer::Missing;
    };
    match packet.rcode() {
        DnsRcode::NoError => {}
        DnsRcode::NXDomain => return DnsAnswer::NoSuchName,
        code => return DnsAnswer::Error(code.into()),
    }
    let mut rest = packet.payload();
    for _ in 0..packet.question_count() {
        let Ok((after, _)) = DnsQuestion::parse(rest) else {
            return DnsAnswer::Missing;
        };
        rest = after;
    }
    let mut addresses: Vec<IpAddr> = Vec::new();
    for _ in 0..packet.answer_record_count() {
        let Ok((after, record)) = DnsRecord::parse(rest) else {
            break;
        };
        rest = after;
        match record.data {
            DnsRecordData::A(address) => addresses.push(address.into()),
            DnsRecordData::Aaaa(address) => addresses.push(address.into()),
            _ => {}
        }
    }
    if addresses.is_empty() {
        DnsAnswer::Records(packet.answer_record_count())
    } else {
        DnsAnswer::Addresses(addresses)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(flags: u16, kind: u16, records: &[(u16, &[u8])]) -> Vec<u8> {
        let mut bytes = Vec::new();
        let count = u16::try_from(records.len()).unwrap();
        for field in [7, flags, 1, count, 0, 0] {
            bytes.extend(field.to_be_bytes());
        }
        bytes.extend(b"\x03www\x07example\x03com\0");
        bytes.extend([kind.to_be_bytes(), 1_u16.to_be_bytes()].concat());
        for (kind, data) in records {
            bytes.extend([0xc0, 12]);
            bytes.extend([kind.to_be_bytes(), 1_u16.to_be_bytes()].concat());
            bytes.extend(60_u32.to_be_bytes());
            bytes.extend(u16::try_from(data.len()).unwrap().to_be_bytes());
            bytes.extend(*data);
        }
        bytes
    }

    #[test]
    fn questions_are_read() {
        for (number, kind) in [(1, "A"), (65, "HTTPS"), (99, "TYPE99")] {
            let expected = ("www.example.com".to_string(), kind.to_string());
            assert_eq!(
                parse_question(&message(0x0100, number, &[])),
                Some(expected)
            );
        }
        let mut hostile = message(0x0100, 1, &[]);
        hostile[13] = 0x1b;
        assert_eq!(parse_question(&hostile).unwrap().0, "?ww.example.com");
    }

    #[test]
    fn answers_are_read() {
        let records: [(u16, &[u8]); 2] = [(5, &[0xc0, 16]), (1, &[192, 0, 2, 1])];
        let address = "192.0.2.1".parse().unwrap();
        for (answer, expected) in [
            (
                message(0x8180, 1, &records),
                DnsAnswer::Addresses(vec![address]),
            ),
            (message(0x8180, 65, &[(65, b"x")]), DnsAnswer::Records(1)),
            (message(0x8180, 28, &[]), DnsAnswer::Records(0)),
            (message(0x8183, 1, &[]), DnsAnswer::NoSuchName),
            (message(0x8182, 1, &[]), DnsAnswer::Error(2)),
        ] {
            assert_eq!(parse_answer(&answer), expected);
        }
    }

    #[test]
    fn broken_messages_have_no_question_and_no_answer() {
        let whole = message(0x8180, 1, &[(1, &[192, 0, 2, 1])]);
        for len in 0..whole.len() {
            let _ = parse_question(&whole[..len]);
            let _ = parse_answer(&whole[..len]);
        }
        assert_eq!(parse_question(b"id query"), None);
        assert_eq!(parse_answer(b"id query"), DnsAnswer::Missing);
    }
}
