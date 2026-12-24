//! Same resolver as Desktop crates/remote/src/dns.rs. Use system getaddrinfo
//! for relay and discovery hosts, including Android network selection. Keep
//! iroh’s native implementation for TXT records.
use iroh::dns::{BoxIter, DnsError, DnsResolver, Resolver, TxtRecordData};
use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    pin::Pin,
    time::Duration,
};

type Lookup<T> = Pin<Box<dyn Future<Output = Result<BoxIter<T>, DnsError>> + Send + 'static>>;

#[derive(Debug, Default)]
struct System;

fn addresses<T: Send + 'static>(name: String, family: fn(IpAddr) -> Option<T>) -> Lookup<T> {
    Box::pin(async move {
        let resolved = tokio::net::lookup_host((name, 0)).await;
        // Tokio already owns the resolved socket addresses. Project the
        // requested family as iroh reads it instead of collecting again.
        let iter: BoxIter<T> = Box::new(
            resolved
                .into_iter()
                .flatten()
                .filter_map(move |addr| family(addr.ip())),
        );
        Ok(iter)
    })
}

impl Resolver for System {
    fn lookup_ipv4(&self, name: String) -> Lookup<Ipv4Addr> {
        addresses(name, |ip| match ip {
            IpAddr::V4(addr) => Some(addr),
            _ => None,
        })
    }
    fn lookup_ipv6(&self, name: String) -> Lookup<Ipv6Addr> {
        addresses(name, |ip| match ip {
            IpAddr::V6(addr) => Some(addr),
            _ => None,
        })
    }
    fn lookup_txt(&self, name: String) -> Lookup<TxtRecordData> {
        Box::pin(async move {
            let resolver = DnsResolver::new();
            let results = resolver.lookup_txt(name, Duration::from_secs(4)).await?;
            let records: BoxIter<TxtRecordData> = Box::new(results.collect::<Vec<_>>().into_iter());
            Ok(records)
        })
    }
    fn clear_cache(&self) {}
    fn reset(&self) -> Box<dyn Resolver> {
        Box::new(System)
    }
}

pub(crate) fn internet() -> iroh::endpoint::Builder {
    iroh::Endpoint::builder(iroh::endpoint::presets::N0).dns_resolver(DnsResolver::custom(System))
}
