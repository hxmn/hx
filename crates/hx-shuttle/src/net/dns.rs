//! Sends DNS queries to the server, and reads them for whoever shows them.

use std::io;
use std::net::IpAddr;
use std::time::Duration;

use smoltcp::wire::{DnsPacket, DnsQuestion, DnsRcode, DnsRecord, DnsRecordData};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::activity::Answer;
use crate::mux::Mux;
use crate::proto::Target;

/// Programs have given up and asked again by then.
const TIMEOUT: Duration = Duration::from_secs(15);

/// The answer to `query`. An error means that the program gets none.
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
    tokio::time::timeout(TIMEOUT, ask).await?
}

/// The name and the type of record that `query` asks for.
pub fn question(query: &[u8]) -> Option<(String, String)> {
    let packet = DnsPacket::new_checked(query).ok()?;
    let (_, question) = DnsQuestion::parse(packet.payload()).ok()?;
    let mut name = String::new();
    for label in packet.parse_name(question.name) {
        if !name.is_empty() {
            name.push('.');
        }
        // Any byte is allowed in a name, but not on a terminal.
        name.extend(label.ok()?.iter().map(|byte| match byte {
            b'!'..=b'~' => char::from(*byte),
            _ => '?',
        }));
    }
    if name.is_empty() {
        name.push('.');
    }
    Some((name, kind(question.type_.into())))
}

fn kind(number: u16) -> String {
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
pub fn read(answer: &[u8]) -> Answer {
    let Ok(packet) = DnsPacket::new_checked(answer) else {
        return Answer::Missing;
    };
    match packet.rcode() {
        DnsRcode::NoError => {}
        DnsRcode::NXDomain => return Answer::NoSuchName,
        code => return Answer::Error(code.into()),
    }
    let mut rest = packet.payload();
    for _ in 0..packet.question_count() {
        let Ok((after, _)) = DnsQuestion::parse(rest) else {
            return Answer::Missing;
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
        Answer::Records(packet.answer_record_count())
    } else {
        Answer::Addresses(addresses)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A query for `www.example.com` with `kind`, or its answer.
    fn message(flags: u16, kind: u16, records: &[(u16, &[u8])]) -> Vec<u8> {
        let mut bytes = Vec::new();
        for field in [7, flags, 1, records.len() as u16, 0, 0] {
            bytes.extend(field.to_be_bytes());
        }
        bytes.extend(b"\x03www\x07example\x03com\0");
        bytes.extend([kind.to_be_bytes(), 1_u16.to_be_bytes()].concat());
        for (kind, data) in records {
            // The name is a pointer to the one in the question.
            bytes.extend([0xc0, 12]);
            bytes.extend([kind.to_be_bytes(), 1_u16.to_be_bytes()].concat());
            bytes.extend(60_u32.to_be_bytes());
            bytes.extend((data.len() as u16).to_be_bytes());
            bytes.extend(*data);
        }
        bytes
    }

    #[test]
    fn questions_are_read() {
        for (number, kind) in [(1, "A"), (65, "HTTPS"), (99, "TYPE99")] {
            let expected = ("www.example.com".to_string(), kind.to_string());
            assert_eq!(question(&message(0x0100, number, &[])), Some(expected));
        }
        let mut hostile = message(0x0100, 1, &[]);
        hostile[13] = 0x1b;
        assert_eq!(question(&hostile).unwrap().0, "?ww.example.com");
    }

    #[test]
    fn answers_are_read() {
        // CNAME, then the address of the other name.
        let records: [(u16, &[u8]); 2] = [(5, &[0xc0, 16]), (1, &[192, 0, 2, 1])];
        let address = "192.0.2.1".parse().unwrap();
        for (answer, expected) in [
            (
                message(0x8180, 1, &records),
                Answer::Addresses(vec![address]),
            ),
            (message(0x8180, 65, &[(65, b"x")]), Answer::Records(1)),
            (message(0x8180, 28, &[]), Answer::Records(0)),
            (message(0x8183, 1, &[]), Answer::NoSuchName),
            (message(0x8182, 1, &[]), Answer::Error(2)),
        ] {
            assert_eq!(read(&answer), expected);
        }
    }

    #[test]
    fn broken_messages_are_no_problem() {
        let whole = message(0x8180, 1, &[(1, &[192, 0, 2, 1])]);
        for len in 0..whole.len() {
            question(&whole[..len]);
            read(&whole[..len]);
        }
        assert_eq!(question(b"id query"), None);
        assert_eq!(read(b"id query"), Answer::Missing);
    }
}
